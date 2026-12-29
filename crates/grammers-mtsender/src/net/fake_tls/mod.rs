// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.
//! Connections to the MTProto proxies that imitate a website with TLS.

use std::io::{self, ErrorKind};
use std::time::{SystemTime, UNIX_EPOCH};

use grammers_mtproto::transport::fake_tls::{
    ClientHello, RECORD_HEADER_LEN, push_records, record_data_len,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// How much data is put in records at once, at most.
const MAX_WRITE_LEN: usize = 64 * 1024;

/// Sends the first message to a proxy, and waits for its answer.
pub(crate) async fn handshake<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    domain: &[u8],
    secret: &[u8; 16],
) -> io::Result<()> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let unix_time = now.map_err(io::Error::other)?.as_secs() as u32;
    let hello = ClientHello::new(domain, secret, unix_time);
    stream.write_all(hello.as_bytes()).await?;

    let mut answer = Vec::new();
    loop {
        let len = ClientHello::answer_len(&answer)
            .ok_or_else(|| invalid_data("the MTProto proxy didn't answer like a website"))?;
        let known = answer.len();
        if len == known {
            break;
        }
        answer.resize(len, 0);
        stream.read_exact(&mut answer[known..]).await?;
    }
    if hello.is_answered_by(&answer, secret) {
        Ok(())
    } else {
        // It may also be the answer of the website, which the proxy asks if it doesn't like something.
        Err(invalid_data(
            "the MTProto proxy has another secret or another time",
        ))
    }
}

/// What's known about the records of a connection.
///
/// The futures of reading and writing can be dropped at any time, and nothing is lost.
#[derive(Default)]
pub(crate) struct Records {
    reader: RecordReader,
    writer: RecordWriter,
}

impl Records {
    pub(crate) fn split(&mut self) -> (&mut RecordReader, &mut RecordWriter) {
        (&mut self.reader, &mut self.writer)
    }
}

#[derive(Default)]
pub(crate) struct RecordReader {
    /// The header of the next record, of which only some bytes may have arrived.
    header: [u8; RECORD_HEADER_LEN],
    header_len: usize,
    /// How much data of the last record is still to be read.
    data_len: usize,
}

impl RecordReader {
    /// Like [`AsyncReadExt::read`], without the headers.
    pub(crate) async fn read<R: AsyncRead + Unpin>(
        &mut self,
        stream: &mut R,
        buffer: &mut [u8],
    ) -> io::Result<usize> {
        while self.data_len == 0 {
            let len = stream.read(&mut self.header[self.header_len..]).await?;
            if len == 0 {
                return if self.header_len == 0 {
                    Ok(0)
                } else {
                    Err(ErrorKind::UnexpectedEof.into())
                };
            }
            self.header_len += len;
            if self.header_len == RECORD_HEADER_LEN {
                self.header_len = 0;
                self.data_len = record_data_len(self.header)
                    .ok_or_else(|| invalid_data("the MTProto proxy sent something else"))?;
            }
        }
        let max_len = buffer.len().min(self.data_len);
        let len = stream.read(&mut buffer[..max_len]).await?;
        self.data_len -= len;
        Ok(len)
    }
}

#[derive(Default)]
pub(crate) struct RecordWriter {
    /// The records that aren't sent yet, from `sent` on.
    records: Vec<u8>,
    sent: usize,
    /// How much data is in those records.
    data_len: usize,
    is_started: bool,
}

impl RecordWriter {
    /// Like [`AsyncWriteExt::write`], but adds the headers.
    ///
    /// If the future is dropped before it finishes, the next data has to be the same, as part of
    /// it may have been sent.
    pub(crate) async fn write<W: AsyncWrite + Unpin>(
        &mut self,
        stream: &mut W,
        data: &[u8],
    ) -> io::Result<usize> {
        if self.records.is_empty() {
            let data = &data[..data.len().min(MAX_WRITE_LEN)];
            push_records(&mut self.records, data, !self.is_started);
            self.data_len = data.len();
            self.is_started = true;
        }
        while self.sent < self.records.len() {
            let len = stream.write(&self.records[self.sent..]).await?;
            if len == 0 {
                return Err(ErrorKind::WriteZero.into());
            }
            self.sent += len;
        }
        self.records.clear();
        self.sent = 0;
        Ok(self.data_len)
    }
}

fn invalid_data(message: &'static str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests;
