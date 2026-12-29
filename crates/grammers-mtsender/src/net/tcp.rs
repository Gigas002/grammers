// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
pub use tokio::net::tcp::{ReadHalf, WriteHalf};
use tracing::info;

use super::ServerAddr;

pub enum NetStream {
    Tcp(TcpStream),
    #[cfg(feature = "proxy")]
    ProxySocks5(tokio_socks::tcp::Socks5Stream<TcpStream>),
}

impl NetStream {
    pub(crate) fn split(&mut self) -> (ReadHalf<'_>, WriteHalf<'_>) {
        match self {
            Self::Tcp(stream) => stream.split(),
            #[cfg(feature = "proxy")]
            Self::ProxySocks5(stream) => stream.split(),
        }
    }

    pub(crate) async fn connect(addr: &ServerAddr) -> Result<Self, std::io::Error> {
        info!("connecting...");
        match addr {
            ServerAddr::Tcp { address } => {
                let stream = TcpStream::connect(address).await?;
                let _ = stream.set_nodelay(true);
                Ok(NetStream::Tcp(stream))
            }
            #[cfg(feature = "proxy")]
            ServerAddr::Proxied { address, proxy } => {
                Self::connect_proxy_stream(address, proxy).await
            }
        }
    }

    #[cfg(feature = "proxy")]
    async fn connect_proxy_stream(
        addr: &std::net::SocketAddr,
        proxy_url: &str,
    ) -> Result<NetStream, std::io::Error> {
        use std::io::{self, ErrorKind};

        let proxy = url::Url::parse(proxy_url)
            .map_err(|err| io::Error::new(ErrorKind::InvalidData, err))?;

        if super::mtproxy::is_mtproxy_parsed(&proxy) {
            let spec = super::mtproxy::parse_url(&proxy)?;
            let proxy_addr = resolve_proxy_host(&spec.host, spec.port).await?;
            let stream = TcpStream::connect(proxy_addr).await?;
            let _ = stream.set_nodelay(true);
            return Ok(NetStream::Tcp(stream));
        }

        let scheme = proxy.scheme();
        if !matches!(scheme, "socks5" | "socks5h" | "http") {
            return Err(io::Error::new(
                ErrorKind::ConnectionAborted,
                format!("proxy scheme not supported: {scheme}"),
            ));
        }

        let host = proxy
            .host()
            .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "proxy host is missing from url"))?;
        let port = proxy
            .port_or_known_default()
            .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "proxy port is missing from url"))?;
        let username = super::http_connect::percent_decode(proxy.username())?;
        let password = super::http_connect::percent_decode(proxy.password().unwrap_or(""))?;

        match scheme {
            "http" => {
                if !matches!(proxy.path(), "" | "/") || proxy.fragment().is_some() {
                    return Err(io::Error::new(
                        ErrorKind::InvalidInput,
                        "HTTP proxy URL cannot have a path or fragment",
                    ));
                }
                let http_only = super::proxy::parse_http_only_query(&proxy)?;
                let proxy_addr = resolve_proxy_host(&host.to_string(), port).await?;
                let mut stream = TcpStream::connect(proxy_addr).await?;
                let _ = stream.set_nodelay(true);
                if !http_only {
                    let authenticate = !username.is_empty() || proxy.password().is_some();
                    let request = super::http_connect::build_request(
                        addr,
                        &username,
                        &password,
                        authenticate,
                    )?;
                    super::http_connect::handshake(&mut stream, &request).await?;
                }
                Ok(NetStream::Tcp(stream))
            }
            "socks5" | "socks5h" => {
                let proxy_addr = resolve_proxy_host(&host.to_string(), port).await?;
                let stream = if username.is_empty() {
                    tokio_socks::tcp::Socks5Stream::connect(proxy_addr, addr).await
                } else {
                    tokio_socks::tcp::Socks5Stream::connect_with_password(
                        proxy_addr, addr, &username, &password,
                    )
                    .await
                }
                .map_err(|err| io::Error::new(ErrorKind::ConnectionAborted, err))?;
                let _ = stream.set_nodelay(true);
                Ok(NetStream::ProxySocks5(stream))
            }
            _ => unreachable!(),
        }
    }

    pub(crate) async fn disconnect(&mut self) -> std::io::Result<()> {
        match self {
            Self::Tcp(stream) => stream.shutdown().await,
            #[cfg(feature = "proxy")]
            Self::ProxySocks5(stream) => stream.shutdown().await,
        }
    }
}

#[cfg(feature = "proxy")]
pub(crate) async fn resolve_proxy_host(
    host: &str,
    port: u16,
) -> std::io::Result<std::net::SocketAddr> {
    use std::io::{self, ErrorKind};
    use std::net::{IpAddr, SocketAddr};

    let host = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(SocketAddr::new(ip, port));
    }

    tokio::net::lookup_host((host, port))
        .await?
        .next()
        .ok_or_else(|| {
            io::Error::new(
                ErrorKind::NotFound,
                format!("proxy host did not return any ip address: {host}"),
            )
        })
}
