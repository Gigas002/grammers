// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! HTTP `CONNECT` proxy tunnel handshake (RFC 9110 §9.3.6).

use std::io::{self, ErrorKind};
use std::net::SocketAddr;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_INFORMATIONAL: usize = 4;

/// The opposite of [`percent_decode`].
pub(crate) fn percent_encode(input: &str) -> String {
    use std::fmt::Write as _;

    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte as char);
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

pub(crate) fn percent_decode(input: &str) -> io::Result<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(io::Error::new(
                    ErrorKind::InvalidInput,
                    "malformed percent-encoding in proxy credentials",
                ));
            }
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            match (hi, lo) {
                (Some(h), Some(l)) => {
                    out.push(((h << 4) | l) as u8);
                    i += 3;
                }
                _ => {
                    return Err(io::Error::new(
                        ErrorKind::InvalidInput,
                        "malformed percent-encoding in proxy credentials",
                    ));
                }
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| {
        io::Error::new(
            ErrorKind::InvalidInput,
            "proxy credentials are not valid UTF-8",
        )
    })
}

pub(crate) fn build_request(
    addr: &SocketAddr,
    username: Option<&str>,
    password: Option<&str>,
) -> io::Result<String> {
    let authenticate = username.is_some() || password.is_some();
    let user = username.unwrap_or_default();
    let pass = password.unwrap_or_default();
    if authenticate
        && (user.contains(':') || user.chars().chain(pass.chars()).any(char::is_control))
    {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "invalid HTTP proxy Basic credentials",
        ));
    }
    if matches!(addr, SocketAddr::V6(v6) if v6.scope_id() != 0) {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "scoped IPv6 targets are not supported by HTTP CONNECT",
        ));
    }

    let mut req = format!("CONNECT {addr} HTTP/1.1\r\nHost: {addr}\r\n");
    if authenticate {
        req.push_str("Proxy-Authorization: Basic ");
        STANDARD.encode_string(format!("{user}:{pass}"), &mut req);
        req.push_str("\r\n");
    }
    req.push_str("\r\n");
    Ok(req)
}

pub(crate) async fn handshake(stream: &mut TcpStream, request: &str) -> io::Result<()> {
    stream.write_all(request.as_bytes()).await?;
    let mut remaining = MAX_HEADER_BYTES;
    for _ in 0..=MAX_INFORMATIONAL {
        let header = read_header(stream, remaining).await?;
        remaining -= header.len();
        if parse_response(&header)? {
            return Ok(());
        }
    }
    Err(io::Error::new(
        ErrorKind::InvalidData,
        "too many informational HTTP CONNECT responses",
    ))
}

fn parse_response(header: &[u8]) -> io::Result<bool> {
    let text = std::str::from_utf8(header).map_err(|_| {
        io::Error::new(
            ErrorKind::InvalidData,
            "non-UTF-8 HTTP CONNECT response header",
        )
    })?;
    let status_line = text
        .split("\r\n")
        .next()
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "empty HTTP CONNECT response"))?;
    let mut parts = status_line.split_ascii_whitespace();
    let version = parts.next().unwrap_or("");
    let code_str = parts.next().unwrap_or("");
    if !(version == "HTTP/1.0" || version == "HTTP/1.1") {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "malformed HTTP CONNECT status line",
        ));
    }
    let code: u16 = code_str.parse().map_err(|_| {
        io::Error::new(ErrorKind::InvalidData, "malformed HTTP CONNECT status code")
    })?;

    match code {
        200..=299 => Ok(true),
        100..=199 if code != 101 => Ok(false),
        407 => Err(io::Error::new(
            ErrorKind::PermissionDenied,
            "HTTP proxy authentication required or rejected (407)",
        )),
        other => Err(io::Error::new(
            ErrorKind::ConnectionRefused,
            format!("HTTP CONNECT rejected with status {other}"),
        )),
    }
}

async fn read_header(stream: &mut TcpStream, limit: usize) -> io::Result<Vec<u8>> {
    let mut header = Vec::with_capacity(limit.min(1024));
    let mut chunk = [0u8; 1024];
    while header.len() < limit {
        let capacity = chunk.len().min(limit - header.len());
        // Peek first so any tunnel payload bytes arriving after `\r\n\r\n` remain in the socket.
        let count = stream.peek(&mut chunk[..capacity]).await?;
        if count == 0 {
            return Err(io::Error::new(
                ErrorKind::UnexpectedEof,
                "EOF during HTTP CONNECT response",
            ));
        }
        let previous = header.len();
        header.extend_from_slice(&chunk[..count]);
        let search_start = previous.saturating_sub(3);
        let end = header[search_start..]
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .map(|offset| search_start + offset + 4);
        if let Some(end) = end {
            header.truncate(end);
        }
        stream.read_exact(&mut header[previous..]).await?;
        if end.is_some() {
            return Ok(header);
        }
    }
    Err(io::Error::new(
        ErrorKind::InvalidData,
        "HTTP CONNECT response headers exceed 16 KiB budget",
    ))
}

#[cfg(test)]
mod tests;
