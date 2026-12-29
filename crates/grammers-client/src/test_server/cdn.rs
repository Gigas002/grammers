// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! A datacenter of the CDN, which proves its identity with a key that isn't Telegram's.

use grammers_crypto::dh::{modpow, modpow_u32};
use grammers_crypto::{generate_key_data_from_nonce, hex};
use grammers_mtsender::RsaKey;
use grammers_tl_types::Cursor;
use sha1::{Digest, Sha1};

use super::*;

/// Its identifier.
pub(crate) const CDN_DC: i32 = 203;

/// The public part of the key, only used for tests.
pub(crate) const RSA_KEY: &str = "\
-----BEGIN RSA PUBLIC KEY-----
MIIBCgKCAQEAzeFcQCp6DkDyKdM6t36hojo6ZKyHWimLcVzINfFlqkK34ZE47CX2
hN51wKu9OLc3MWIbzM/lc1HfJ5t1EkAYbHbrewrouf4RcCmvNwCh6EXTl3ed88Ei
MdanOBMD9sQQ5c5b7L+l+5dgQ8TaY06MYP8zJaBz20AHAKw1dCLUOowea59XpBof
l3y4Jb4wGYs0zItNRAYiVYXkT2/iNfoWMRf4cLOnvH35UH5T66zsmvy9oB6JejNQ
jviNFowoGVbMFzvXCaLXK7iwxMt7ZcX4CiTST6y5w/EJlp3n45/sqbpmmTD4uyDo
QVJlMMN6PSFzfm0cT1ourZ4Hf+6uIH5bqwIDAQAB
-----END RSA PUBLIC KEY-----";
const RSA_MODULUS: &str = "\
    cde15c402a7a0e40f229d33ab77ea1a23a3a64ac875a298b715cc835f165aa42\
    b7e19138ec25f684de75c0abbd38b73731621bcccfe57351df279b751240186c\
    76eb7b0ae8b9fe117029af3700a1e845d397779df3c12231d6a7381303f6c410\
    e5ce5becbfa5fb976043c4da634e8c60ff3325a073db400700ac357422d43a8c\
    1e6b9f57a41a1f977cb825be30198b34cc8b4d4406225585e44f6fe235fa1631\
    17f870b3a7bc7df9507e53ebacec9afcbda01e897a33508ef88d168c281956cc\
    173bd709a2d72bb8b0c4cb7b65c5f80a24d24facb9c3f109969de7e39feca9ba\
    669930f8bb20e841526530c37a3d21737e6d1c4f5a2ead9e077feeae207e5bab";
const RSA_PRIVATE_EXPONENT: &str = "\
    1d2b118bd1b8cb2e2e60f89938080bd4551592cfd2b9566b781b220e6a6df1ea\
    53ecf44b3141cba455742f60e5851488104a0b1040600caf8bc32bc63158bd5d\
    1898122da07d415ead1a6ac58b246529076a4d3b269eb53e845fda94ef19d5fb\
    62e392a87f1a80039952e09fe433ebb58e526bc148c8c65077aaee43ceef6c7f\
    ce7e12c73814de6fe6cc3e7bbba0011f3632653d22b471cbb82bea2506e46c31\
    776e048fb52579e0466d6cca980a46e1553321d1d4a35330b6731b3ca481b4ec\
    987a61d8033c957035500d3a59259b3a5125fb7c9134d8d44401eb77a862d469\
    97d84f1490fead2bac7e11c87d94fb948c04246be3b4ba41060513acc5b7ff39";

/// The authorization keys that the server knows about.
#[derive(Clone, Default)]
pub(crate) struct AuthKeys(Arc<Mutex<Vec<[u8; 256]>>>);

impl AuthKeys {
    pub(crate) fn len(&self) -> usize {
        self.0.lock().unwrap().len()
    }

    /// Forgets all, like when they expire.
    pub(crate) fn clear(&self) {
        self.0.lock().unwrap().clear();
    }

    /// The one with the identifier that a payload starts with.
    fn find(&self, payload: &[u8]) -> Option<[u8; 256]> {
        let keys = self.0.lock().unwrap();
        keys.iter()
            .find(|key| payload.starts_with(&AuthKey::from_bytes(**key).key_id()))
            .copied()
    }
}

/// Like [`super::client`], but the handler also answers the requests to a datacenter of the CDN.
pub(crate) async fn client(
    handler: impl FnMut(i32, &[u8]) -> Answer + Send + 'static,
) -> (Client, AuthKeys) {
    let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    let option = tl::types::DcOption {
        ipv6: false,
        media_only: false,
        tcpo_only: false,
        cdn: true,
        r#static: false,
        this_port_only: false,
        id: CDN_DC,
        ip_address: address.ip().to_string(),
        port: address.port().into(),
        secret: None,
    };

    let handler: Handler = Arc::new(Mutex::new(handler));
    let auth_keys = AuthKeys::default();
    let (cdn_handler, known_keys) = (Arc::clone(&handler), auth_keys.clone());
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(serve(stream, Arc::clone(&cdn_handler), known_keys.clone()));
        }
    });
    (start(handler, vec![option.into()]).await, auth_keys)
}

/// Answers the requests of a connection until it's closed.
async fn serve(stream: TcpStream, handler: Handler, auth_keys: AuthKeys) -> Option<()> {
    let mut connection = Connection { stream, sent: 0 };
    loop {
        let payload = connection.read().await?;
        if payload.starts_with(&[0; 8]) {
            let auth_key = handshake(&mut connection, &payload).await?;
            auth_keys.0.lock().unwrap().push(auth_key);
            continue;
        }
        let Some(auth_key) = auth_keys.find(&payload) else {
            let error = (-404i32).to_le_bytes();
            return connection.stream.write_all(&error).await.ok();
        };
        let (session_id, messages) = decrypt(&auth_key, &payload);
        for (msg_id, body) in messages {
            let constructor = u32::from_bytes(&body).unwrap();
            let answer = if constructor == tl::functions::Ping::CONSTRUCTOR_ID {
                let tl::functions::Ping { ping_id } =
                    tl::functions::Ping::from_boxed_bytes(&body).unwrap();
                tl::enums::Pong::from(tl::types::Pong { msg_id, ping_id }).to_bytes()
            } else if constructor == tl::functions::GetFutureSalts::CONSTRUCTOR_ID {
                future_salts(msg_id)
            } else if is_ignored(constructor) {
                continue;
            } else {
                let answer = (handler.lock().unwrap())(CDN_DC, without_header(&body));
                rpc_result(msg_id, answer)
            };
            connection
                .write_encrypted(&auth_key, session_id, &answer)
                .await?;
        }
    }
}

/// The client only makes other requests after it has salts for later. They aren't checked.
fn future_salts(req_msg_id: i64) -> Vec<u8> {
    let now = (new_message_id(0) >> 32) as i32;
    let salt = |salt: i32| {
        let valid_since = now + 1800 * (salt - 1);
        tl::types::FutureSalt {
            valid_since,
            valid_until: valid_since + 3600,
            salt: salt.into(),
        }
    };
    let salts: tl::enums::FutureSalts = tl::types::FutureSalts {
        req_msg_id,
        now,
        salts: tl::RawVec(vec![salt(1), salt(2)]),
    }
    .into();
    salts.to_bytes()
}

/// The request itself. The header must not say anything about the device.
fn without_header(body: &[u8]) -> &[u8] {
    let mut header = Cursor::from_slice(body);
    let mut number = || u32::deserialize(&mut header).unwrap();
    assert_eq!(
        number(),
        tl::functions::InvokeWithLayer::<tl::functions::Ping>::CONSTRUCTOR_ID
    );
    assert_eq!(number(), tl::LAYER as u32);
    assert_eq!(
        number(),
        tl::functions::InitConnection::<tl::functions::Ping>::CONSTRUCTOR_ID
    );
    let (_flags, _api_id) = (number(), number());
    let mut text = || String::deserialize(&mut header).unwrap();
    assert_eq!([text(), text()], ["n/a", "n/a"]);
    let (_app_version, _system_lang_code) = (text(), text());
    assert_eq!([text(), text()], ["", ""]);
    &body[header.pos()..]
}

/// Generates an authorization key like in <https://core.telegram.org/mtproto/auth_key>.
async fn handshake(connection: &mut Connection, first: &[u8]) -> Option<[u8; 256]> {
    // Without the ID of the key, the ID of the message, and its length.
    const HEADER: usize = 20;
    const G: i32 = 4;

    let request = tl::functions::ReqPqMulti::from_boxed_bytes(&first[HEADER..]).unwrap();
    let nonce = request.nonce;
    let server_nonce = [7; 16];
    let answer: tl::enums::ResPq = tl::types::ResPq {
        nonce,
        server_nonce,
        pq: 1470626929934143021u64.to_be_bytes().to_vec(),
        server_public_key_fingerprints: vec![RsaKey::from_pem(RSA_KEY).unwrap().fingerprint()],
    }
    .into();
    write_plain(connection, &answer.to_bytes()).await?;

    let request = connection.read().await?;
    let request = tl::functions::ReqDhParams::from_boxed_bytes(&request[HEADER..]).unwrap();
    let data = tl::enums::PQInnerData::from_bytes(&rsa_decrypt(&request.encrypted_data)).unwrap();
    let tl::enums::PQInnerData::TempDc(data) = data else {
        panic!("not a temporary key: {data:?}");
    };
    assert_eq!(data.dc, CDN_DC);
    assert!(data.expires_in > 0);
    let new_nonce = data.new_nonce;

    let prime: [u8; 256] = hex::from_hex(DH_PRIME).try_into().unwrap();
    let a = [5; 256];
    let answer: tl::enums::ServerDhInnerData = tl::types::ServerDhInnerData {
        nonce,
        server_nonce,
        g: G,
        dh_prime: prime.to_vec(),
        g_a: modpow_u32(G as u32, &a, &prime).unwrap().to_vec(),
        server_time: (new_message_id(0) >> 32) as i32,
    }
    .into();
    let answer = answer.to_bytes();
    let mut encrypted_answer = Sha1::digest(&answer).to_vec();
    encrypted_answer.extend(answer);
    encrypted_answer.resize(encrypted_answer.len().next_multiple_of(16), 0);
    let (key, iv) = generate_key_data_from_nonce(&server_nonce, &new_nonce);
    aes::ige_encrypt(&mut encrypted_answer, &key, &iv);
    let answer: tl::enums::ServerDhParams = tl::types::ServerDhParamsOk {
        nonce,
        server_nonce,
        encrypted_answer,
    }
    .into();
    write_plain(connection, &answer.to_bytes()).await?;

    let request = connection.read().await?;
    let request = tl::functions::SetClientDhParams::from_boxed_bytes(&request[HEADER..]).unwrap();
    let mut data = request.encrypted_data;
    aes::ige_decrypt(&mut data, &key, &iv);
    let tl::enums::ClientDhInnerData::Data(data) =
        tl::enums::ClientDhInnerData::from_bytes(&data[20..]).unwrap();
    let auth_key = *modpow(&data.g_b, &a, &prime).unwrap();
    let answer: tl::enums::SetClientDhParamsAnswer = tl::types::DhGenOk {
        nonce,
        server_nonce,
        new_nonce_hash1: AuthKey::from_bytes(auth_key).calc_new_nonce_hash(&new_nonce, 1),
    }
    .into();
    write_plain(connection, &answer.to_bytes()).await?;
    Some(auth_key)
}

async fn write_plain(connection: &mut Connection, body: &[u8]) -> Option<()> {
    let mut payload = vec![0; 8];
    payload.extend(new_message_id(connection.sent).to_le_bytes());
    payload.extend((body.len() as i32).to_le_bytes());
    payload.extend(body);
    connection.write(&payload).await
}

/// Undoes what `RSA_PAD` does, and returns the data with its padding.
fn rsa_decrypt(encrypted: &[u8]) -> Vec<u8> {
    let modulus = hex::from_hex(RSA_MODULUS).try_into().unwrap();
    let exponent = hex::from_hex(RSA_PRIVATE_EXPONENT).try_into().unwrap();
    let decrypted = modpow(encrypted, &exponent, &modulus).unwrap();
    let (temp_key_xor, aes_encrypted) = decrypted.split_at(32);

    let hash = sha256_concat(&[aes_encrypted]);
    let temp_key = std::array::from_fn(|i| temp_key_xor[i] ^ hash[i]);
    let mut data = aes_encrypted.to_vec();
    aes::ige_decrypt(&mut data, &temp_key, &[0; 32]);
    data.truncate(192);
    data.reverse();
    data
}
