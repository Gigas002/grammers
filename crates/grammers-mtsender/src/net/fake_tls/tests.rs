// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.
use grammers_crypto::fake_tls::hmac_sha256;
use tokio::io::{DuplexStream, duplex};

use super::*;

const SECRET: [u8; 16] = [0x71; 16];

/// The result of a future if it's ready, as it's dropped otherwise.
async fn poll_once<F: Future>(future: F) -> Option<F::Output> {
    tokio::select! {
        biased;
        result = future => Some(result),
        () = std::future::ready(()) => None,
    }
}

fn data(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
}

#[tokio::test]
async fn data_is_read_from_records_that_arrive_in_pieces() {
    let data = data(700);
    let mut records = Vec::new();
    for data in [&data[..1], &[], &data[1..500], &data[500..]] {
        records.extend([0x17, 0x03, 0x03]);
        records.extend((data.len() as u16).to_be_bytes());
        records.extend(data);
    }

    let (mut client, mut server) = duplex(1024);
    let mut reader = RecordReader::default();
    let mut received: Vec<u8> = Vec::new();
    let mut buffer = [0; 100];
    for piece in records.chunks(3) {
        server.write_all(piece).await.unwrap();
        // All of these futures are dropped while they wait for the next piece.
        while let Some(len) = poll_once(reader.read(&mut client, &mut buffer)).await {
            received.extend(&buffer[..len.unwrap()]);
        }
    }
    assert_eq!(received, data);
    drop(server);
    assert_eq!(reader.read(&mut client, &mut buffer).await.unwrap(), 0);
}

#[tokio::test]
async fn invalid_records_are_errors() {
    for (records, expected) in [
        // An alert.
        (&[0x15, 3, 3, 0, 2, 2, 40][..], ErrorKind::InvalidData),
        (&[0x17, 3, 3][..], ErrorKind::UnexpectedEof),
    ] {
        let (mut client, mut server) = duplex(1024);
        server.write_all(records).await.unwrap();
        drop(server);
        let mut reader = RecordReader::default();
        let error = reader.read(&mut client, &mut [0; 10]).await.unwrap_err();
        assert_eq!(error.kind(), expected);
    }
}

#[tokio::test]
async fn data_is_written_once_if_futures_are_dropped() {
    let data = data(MAX_WRITE_LEN + 5000);
    let (mut client, mut server) = duplex(1000);
    let mut writer = RecordWriter::default();
    let mut received = Vec::new();
    let mut sent = 0;
    while sent < data.len() {
        match poll_once(writer.write(&mut client, &data[sent..])).await {
            Some(len) => sent += len.unwrap(),
            None => {
                let len = server.read_buf(&mut received).await.unwrap();
                assert_ne!(len, 0);
            }
        }
    }
    drop(client);
    server.read_to_end(&mut received).await.unwrap();

    let mut expected = Vec::new();
    push_records(&mut expected, &data[..MAX_WRITE_LEN], true);
    push_records(&mut expected, &data[MAX_WRITE_LEN..], false);
    assert!(received == expected);
}

/// Reads the message of the client, and returns its random bytes.
async fn read_hello(server: &mut DuplexStream) -> Vec<u8> {
    let mut hello = vec![0; 5];
    server.read_exact(&mut hello).await.unwrap();
    let len = u16::from_be_bytes([hello[3], hello[4]]);
    hello.resize(5 + usize::from(len), 0);
    server.read_exact(&mut hello[5..]).await.unwrap();
    hello[11..43].to_vec()
}

fn answer(hello_random: &[u8], secret: &[u8; 16]) -> Vec<u8> {
    let mut answer = vec![0x16, 0x03, 0x03, 0x00, 0x7a];
    answer.resize(5 + 0x7a, 0);
    push_records(&mut answer, &data(2000), true);
    let random = hmac_sha256(secret, &[hello_random, &answer]);
    answer[11..43].copy_from_slice(&random);
    answer
}

#[tokio::test]
async fn handshake_needs_a_proxy_that_knows_the_secret() {
    let (mut client, mut server) = duplex(100);
    let proxy = async {
        let answer = answer(&read_hello(&mut server).await, &SECRET);
        server.write_all(&answer).await.unwrap();
        server.write_all(b"next").await.unwrap();
    };
    let connection = async {
        handshake(&mut client, b"example.com", &SECRET)
            .await
            .unwrap();
        // What comes after the answer is still there.
        let mut next = [0; 4];
        client.read_exact(&mut next).await.unwrap();
        assert_eq!(&next, b"next");
    };
    tokio::join!(proxy, connection);

    for is_website in [true, false] {
        let (mut client, mut server) = duplex(10_000);
        let proxy = async {
            let random = read_hello(&mut server).await;
            let answer = if is_website {
                answer(&random, &[0; 16])
            } else {
                b"HTTP/1.1 400 Bad Request\r\n\r\n".to_vec()
            };
            server.write_all(&answer).await.unwrap();
        };
        let (error, ()) = tokio::join!(handshake(&mut client, b"example.com", &SECRET), proxy);
        assert_eq!(error.unwrap_err().kind(), ErrorKind::InvalidData);
    }

    let (mut client, mut server) = duplex(10_000);
    let proxy = async {
        read_hello(&mut server).await;
        drop(server);
    };
    let (error, ()) = tokio::join!(handshake(&mut client, b"example.com", &SECRET), proxy);
    assert_eq!(error.unwrap_err().kind(), ErrorKind::UnexpectedEof);
}
