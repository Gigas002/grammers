// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Datacenters in this machine, which answer the requests of a real client as a test says.
//!
//! They only support what the client needs: the "full" transport, a fixed authorization key, and
//! requests small enough to not be compressed.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use grammers_crypto::{AuthKey, aes, sha256_concat};
use grammers_mtsender::{ConnectionParams, NoRetries, SenderPool};
use grammers_session::SessionData;
use grammers_session::storages::MemorySession;
use grammers_session::types::{DcOption, PeerAuth, PeerId, PeerInfo};
use grammers_tl_types::{self as tl, Deserializable, Identifiable, Serializable};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::Client;

/// The datacenter that the account belongs to.
pub(crate) const HOME_DC: i32 = 2;
/// Another datacenter, where requests can be sent to as well.
pub(crate) const OTHER_DC: i32 = 4;
/// The logged-in account.
pub(crate) const SELF_ID: i64 = 1234;

const AUTH_KEY: [u8; 256] = [0x42; 256];
const MSG_CONTAINER: u32 = 0x73f1f8dc;
const RPC_RESULT: u32 = 0xf35c6d01;

/// The result of a request, or the code and name of an error.
pub(crate) type Answer = Result<Vec<u8>, (i32, &'static str)>;

type Handler = Arc<Mutex<dyn FnMut(i32, &[u8]) -> Answer + Send>>;

/// A client whose requests are answered by the handler, given the datacenter and the request.
pub(crate) async fn client(handler: impl FnMut(i32, &[u8]) -> Answer + Send + 'static) -> Client {
    let handler: Handler = Arc::new(Mutex::new(handler));
    let mut session = SessionData {
        home_dc: HOME_DC,
        ..Default::default()
    };
    for id in [HOME_DC, OTHER_DC] {
        let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let SocketAddr::V4(ipv4) = listener.local_addr().unwrap() else {
            unreachable!()
        };
        session.dc_options.insert(
            id,
            DcOption {
                id,
                ipv4,
                ipv6: SocketAddrV6::new(Ipv6Addr::LOCALHOST, 0, 0, 0),
                auth_key: Some(AUTH_KEY),
            },
        );
        tokio::spawn(accept(listener, id, Arc::clone(&handler)));
    }
    session.peer_infos.insert(
        PeerId::user_unchecked(SELF_ID),
        PeerInfo::User {
            id: SELF_ID,
            auth: Some(PeerAuth::default()),
            bot: Some(false),
            is_self: Some(true),
        },
    );

    let pool = SenderPool::with_configuration(
        Arc::new(MemorySession::from(session)),
        1,
        ConnectionParams {
            retry_policy: Box::new(NoRetries),
            ..Default::default()
        },
    );
    tokio::spawn(pool.runner.run());
    Client::new(pool.handle)
}

async fn accept(listener: TcpListener, dc_id: i32, handler: Handler) {
    while let Ok((stream, _)) = listener.accept().await {
        tokio::spawn(serve(stream, dc_id, Arc::clone(&handler)));
    }
}

/// Answers the requests of a connection until it's closed.
async fn serve(mut stream: TcpStream, dc_id: i32, handler: Handler) {
    let mut sent = 0;
    while let Some((session_id, messages)) = receive(&mut stream).await {
        for (msg_id, body) in messages {
            let constructor = u32::from_bytes(&body).unwrap();
            let answer = if constructor
                == tl::functions::InvokeWithLayer::<tl::functions::help::GetConfig>::CONSTRUCTOR_ID
            {
                Ok(config(dc_id))
            } else if [
                tl::types::MsgsAck::CONSTRUCTOR_ID,
                tl::functions::PingDelayDisconnect::CONSTRUCTOR_ID,
            ]
            .contains(&constructor)
            {
                continue;
            } else {
                (handler.lock().unwrap())(dc_id, &body)
            };

            let mut result = RPC_RESULT.to_bytes();
            result.extend(msg_id.to_bytes());
            match answer {
                Ok(body) => result.extend(body),
                Err((error_code, name)) => {
                    let error_message = name.to_owned();
                    let error = tl::enums::RpcError::from(tl::types::RpcError {
                        error_code,
                        error_message,
                    });
                    result.extend(error.to_bytes());
                }
            }
            let packet = pack(session_id, sent, &result);
            sent += 1;
            if stream.write_all(&packet).await.is_err() {
                return;
            }
        }
    }
}

/// Everything not listed is empty.
fn config(this_dc: i32) -> Vec<u8> {
    let mut config = tl::types::Config::CONSTRUCTOR_ID.to_bytes();
    config.extend([0; 12]); // flags, date, expires
    config.extend(false.to_bytes());
    config.extend(this_dc.to_bytes());
    config.extend(Vec::<tl::enums::DcOption>::new().to_bytes());
    config.resize(config.len() + 128, 0);
    config
}

/// The keys to encrypt or decrypt a message with the given `msg_key`.
fn derive_keys(msg_key: &[u8], x: usize) -> ([u8; 32], [u8; 32]) {
    let a = sha256_concat(&[msg_key, &AUTH_KEY[x..x + 36]]);
    let b = sha256_concat(&[&AUTH_KEY[x + 40..x + 76], msg_key]);
    let mix = |outer: [u8; 32], inner: [u8; 32]| {
        std::array::from_fn(|i| {
            if (8..24).contains(&i) {
                inner[i]
            } else {
                outer[i]
            }
        })
    };
    (mix(a, b), mix(b, a))
}

/// The session, and the ID and body of all messages in the next packet.
async fn receive(stream: &mut TcpStream) -> Option<(i64, Vec<(i64, Vec<u8>)>)> {
    let len = stream.read_i32_le().await.ok()?;
    let mut packet = vec![0; len as usize - 4];
    stream.read_exact(&mut packet).await.ok()?;

    // Sequence, payload (key ID, message key, and data) and checksum.
    let end = packet.len() - 4;
    let (key, iv) = derive_keys(&packet[12..28], 0);
    let data = &mut packet[28..end];
    aes::ige_decrypt(data, &key, &iv);

    // Salt, session, message ID, sequence, length and body.
    let session_id = i64::from_bytes(&data[8..]).unwrap();
    let mut messages = Vec::new();
    unpack(&data[16..], &mut messages);
    Some((session_id, messages))
}

/// Adds the message that starts with its ID, or all the ones it contains.
fn unpack(data: &[u8], messages: &mut Vec<(i64, Vec<u8>)>) -> usize {
    let len = i32::from_bytes(&data[12..]).unwrap() as usize;
    let body = &data[16..16 + len];
    if u32::from_bytes(body).unwrap() == MSG_CONTAINER {
        let mut offset = 8;
        for _ in 0..i32::from_bytes(&body[4..]).unwrap() {
            offset += unpack(&body[offset..], messages);
        }
    } else {
        messages.push((i64::from_bytes(data).unwrap(), body.to_vec()));
    }
    16 + len
}

fn pack(session_id: i64, sent: i32, body: &[u8]) -> Vec<u8> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    // Unique as long as less than a million messages are sent every second.
    let msg_id = ((now.as_secs() as i64) << 32) | (i64::from(sent) << 2) | 1;

    let salt = 0i64;
    let sequence = sent * 2 + 1;
    let mut data = Vec::new();
    data.extend(salt.to_le_bytes());
    data.extend(session_id.to_le_bytes());
    data.extend(msg_id.to_le_bytes());
    data.extend(sequence.to_le_bytes());
    data.extend((body.len() as i32).to_le_bytes());
    data.extend(body);
    data.resize((data.len() + 12).next_multiple_of(16), 0);

    let msg_key = &sha256_concat(&[&AUTH_KEY[96..128], &data])[8..24];
    let (key, iv) = derive_keys(msg_key, 8);
    aes::ige_encrypt(&mut data, &key, &iv);

    let mut packet = Vec::new();
    packet.extend((data.len() as i32 + 36).to_le_bytes());
    packet.extend(sent.to_le_bytes());
    packet.extend(AuthKey::from_bytes(AUTH_KEY).key_id());
    packet.extend(msg_key);
    packet.extend(data);
    packet.extend(crc32(&packet).to_le_bytes());
    packet
}

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(u32::MAX, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| {
            (crc >> 1) ^ (0xedb88320 & (crc & 1).wrapping_neg())
        })
    })
}

/// A message with nothing but the given values.
pub(crate) fn message(id: i32, peer: PeerId, date: i32, text: &str) -> tl::enums::Message {
    let mut message = tl::types::Message::CONSTRUCTOR_ID.to_bytes();
    message.extend([0; 8]); // flags
    message.extend(id.to_bytes());
    message.extend(tl::enums::Peer::from(peer).to_bytes());
    message.extend(date.to_bytes());
    message.extend(text.to_owned().to_bytes());
    tl::enums::Message::from_bytes(&message).unwrap()
}

/// A part of the messages that match a request.
pub(crate) fn messages_slice(messages: Vec<tl::enums::Message>) -> Answer {
    let messages: tl::enums::messages::Messages = tl::types::messages::MessagesSlice {
        inexact: false,
        count: 1000,
        next_rate: None,
        offset_id_offset: None,
        search_flood: None,
        messages,
        topics: vec![],
        chats: vec![],
        users: vec![],
    }
    .into();
    Ok(messages.to_bytes())
}
