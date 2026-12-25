// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! MTProto proxy URL parsing and obfuscated transport construction.
//!
//! Supports `mtproto://`, `mtproxy://`, `mtp://`, and `tg://proxy?server=...&port=...&secret=...`
//! URLs with standard 16-byte secrets (abridged obfuscated transport) and `dd`-prefixed
//! 17-byte secrets (padded-intermediate obfuscated transport).

use std::fmt;
use std::io::{self, ErrorKind};

use base64::{Engine as _, engine::general_purpose};
use grammers_mtproto::transport::{Abridged, Obfuscated, PaddedIntermediate, Transport};
use url::{Host, Url};

#[derive(Clone)]
pub(crate) struct MtProxySecret {
    pub(crate) key: [u8; 16],
    pub(crate) padded: bool,
}

impl fmt::Debug for MtProxySecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MtProxySecret")
            .field("padded", &self.padded)
            .field("key", &"[REDACTED]")
            .finish()
    }
}

impl MtProxySecret {
    pub(crate) fn parse(encoded: &str) -> io::Result<Self> {
        if encoded.len() > 256 {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "MTProto proxy secret is too long",
            ));
        }
        let decoded = decode_hex(encoded)
            .or_else(|| general_purpose::URL_SAFE_NO_PAD.decode(encoded).ok())
            .or_else(|| general_purpose::URL_SAFE.decode(encoded).ok())
            .or_else(|| general_purpose::STANDARD_NO_PAD.decode(encoded).ok())
            .or_else(|| general_purpose::STANDARD.decode(encoded).ok())
            .ok_or_else(|| {
                io::Error::new(ErrorKind::InvalidInput, "invalid MTProto proxy secret")
            })?;

        match decoded.as_slice() {
            key if key.len() == 16 => Ok(Self {
                key: key.try_into().unwrap(),
                padded: false,
            }),
            [0xdd, key @ ..] if key.len() == 16 => Ok(Self {
                key: key.try_into().unwrap(),
                padded: true,
            }),
            _ => Err(io::Error::new(
                ErrorKind::InvalidInput,
                "unsupported MTProto proxy secret format (expected 16-byte or dd-prefixed 17-byte secret)",
            )),
        }
    }
}

fn decode_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || s.is_empty() {
        return None;
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let (chunks, remainder) = bytes.as_chunks::<2>();
    if !remainder.is_empty() {
        return None;
    }
    for [hi_b, lo_b] in chunks {
        let hi = (*hi_b as char).to_digit(16)?;
        let lo = (*lo_b as char).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
    }
    Some(out)
}

/// Parsed MTProto proxy connection parameters.
#[derive(Clone, Debug)]
pub(crate) struct MtProxySpec {
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) secret: MtProxySecret,
}

impl MtProxySpec {
    pub(crate) fn build_transport(&self, dc_id: i16) -> io::Result<Box<dyn Transport + Send>> {
        if dc_id == 0 {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "MTProto proxy DC id must be non-zero",
            ));
        }
        if self.secret.padded {
            Ok(Box::new(Obfuscated::with_secret(
                PaddedIntermediate::new(),
                &self.secret.key,
                Some(dc_id),
            )))
        } else {
            Ok(Box::new(Obfuscated::with_secret(
                Abridged::new(),
                &self.secret.key,
                Some(dc_id),
            )))
        }
    }
}

/// Returns `true` if `proxy_url` uses an MTProto proxy scheme (`mtproto://`, `mtproxy://`,
/// `mtp://`, or `tg://proxy?...`).
pub fn is_mtproxy_url(proxy_url: &str) -> bool {
    let Ok(url) = Url::parse(proxy_url) else {
        return false;
    };
    is_mtproxy_parsed(&url)
}

pub(crate) fn is_mtproxy_parsed(url: &Url) -> bool {
    matches!(url.scheme(), "mtproto" | "mtproxy" | "mtp" | "tg")
}

pub(crate) fn parse_url(url: &Url) -> io::Result<MtProxySpec> {
    if url.password().is_some() || url.fragment().is_some() {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "invalid MTProto proxy URL components",
        ));
    }

    let is_tg_link = match (url.scheme(), url.host_str(), url.path()) {
        ("mtproto" | "mtproxy" | "mtp", _, "" | "/") => false,
        ("tg", Some("proxy"), "" | "/") => true,
        _ => {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "invalid MTProto proxy URL",
            ));
        }
    };

    let mut server: Option<String> = None;
    let mut port: Option<String> = None;
    let mut secret: Option<String> = if !is_tg_link && !url.username().is_empty() {
        Some(url.username().to_owned())
    } else {
        None
    };

    for (name, value) in url.query_pairs() {
        let slot = match name.as_ref() {
            "secret" => &mut secret,
            "server" if is_tg_link => &mut server,
            "port" if is_tg_link => &mut port,
            _ => {
                return Err(io::Error::new(
                    ErrorKind::InvalidInput,
                    "unsupported MTProto proxy URL query parameter",
                ));
            }
        };
        if slot.replace(value.into_owned()).is_some() {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "duplicate MTProto proxy URL parameter",
            ));
        }
    }

    let (host, port) = if is_tg_link {
        let server = server.ok_or_else(|| {
            io::Error::new(ErrorKind::NotFound, "MTProto proxy server is missing")
        })?;
        let host = if let Ok(ip) = server.parse::<std::net::IpAddr>() {
            ip.to_string()
        } else {
            Host::parse(&server)
                .map_err(|_| io::Error::new(ErrorKind::InvalidInput, "invalid MTProto proxy host"))?
                .to_string()
        };
        let port = port
            .and_then(|p| p.parse::<u16>().ok())
            .filter(|&p| p != 0)
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "invalid MTProto proxy port"))?;
        (host, port)
    } else {
        let host = url
            .host()
            .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "MTProto proxy host is missing"))?;
        let port = url
            .port()
            .filter(|&p| p != 0)
            .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "MTProto proxy port is missing"))?;
        (host.to_string(), port)
    };

    let host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_owned();
    if host.is_empty() {
        return Err(io::Error::new(
            ErrorKind::NotFound,
            "MTProto proxy host is missing",
        ));
    }

    let secret_str = secret.as_deref().ok_or_else(|| {
        io::Error::new(ErrorKind::InvalidInput, "MTProto proxy secret is missing")
    })?;

    Ok(MtProxySpec {
        host,
        port,
        secret: MtProxySecret::parse(secret_str)?,
    })
}

/// Builds the obfuscated MTProto [`Transport`] required by an MTProto proxy URL for `dc_id`.
pub fn transport_for_proxy(proxy_url: &str, dc_id: i16) -> io::Result<Box<dyn Transport + Send>> {
    let url = Url::parse(proxy_url).map_err(|err| io::Error::new(ErrorKind::InvalidData, err))?;
    let spec = parse_url(&url)?;
    spec.build_transport(dc_id)
}

#[cfg(test)]
mod tests;
