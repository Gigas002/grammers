// Copyright 2026 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Typed proxy configuration, latency probing (`ping_proxy`), and failover rotation (`ProxyPool`).

use std::fmt;
use std::io::{self, ErrorKind};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::net::TcpStream;

use super::http_connect;
use super::mtproxy::{self, MtProxySecret, MtProxySpec};
use super::tcp::{NetStream, resolve_proxy_host};

#[cfg(test)]
mod tests;

/// Typed proxy configuration supporting SOCKS5, HTTP (`CONNECT` or `http_only`), and MTProto proxies.
///
/// Credentials and secrets are always redacted in [`fmt::Debug`].
#[derive(Clone, PartialEq, Eq)]
pub enum ProxyConfig {
    /// SOCKS5 proxy (`socks5://` / `socks5h://`).
    Socks5 {
        host: String,
        port: u16,
        username: Option<String>,
        password: Option<String>,
    },
    /// HTTP proxy (`http://`), either tunneling via `CONNECT` (`http_only: false`)
    /// or plain HTTP-only (`http_only: true`).
    Http {
        host: String,
        port: u16,
        username: Option<String>,
        password: Option<String>,
        http_only: bool,
    },
    /// MTProto proxy (`mtproto://`, `mtproxy://`, `mtp://`, `tg://proxy`).
    MtProto {
        host: String,
        port: u16,
        secret: String,
    },
}

impl fmt::Debug for ProxyConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Socks5 {
                host,
                port,
                username,
                password,
            } => f
                .debug_struct("Socks5")
                .field("host", host)
                .field("port", port)
                .field("has_username", &username.is_some())
                .field("password", &password.as_ref().map(|_| "[REDACTED]"))
                .finish(),
            Self::Http {
                host,
                port,
                username,
                password,
                http_only,
            } => f
                .debug_struct("Http")
                .field("host", host)
                .field("port", port)
                .field("has_username", &username.is_some())
                .field("password", &password.as_ref().map(|_| "[REDACTED]"))
                .field("http_only", http_only)
                .finish(),
            Self::MtProto { host, port, .. } => f
                .debug_struct("MtProto")
                .field("host", host)
                .field("port", port)
                .field("secret", &"[REDACTED]")
                .finish(),
        }
    }
}

impl ProxyConfig {
    /// Parses a proxy URL (`socks5://`, `socks5h://`, `http://`, `mtproto://`, `mtproxy://`,
    /// `mtp://`, or `tg://proxy`).
    ///
    /// For `http://` URLs, an optional `?http_only=1` / `?http_only=true` query parameter
    /// enables [`ProxyConfig::Http`] with `http_only: true`.
    pub fn from_url(proxy_url: &str) -> io::Result<Self> {
        let parsed = url::Url::parse(proxy_url)
            .map_err(|err| io::Error::new(ErrorKind::InvalidInput, err))?;

        if mtproxy::is_mtproxy_parsed(&parsed) {
            let spec = mtproxy::parse_url(&parsed)?;
            return Ok(Self::MtProto {
                secret: spec.secret.to_hex(),
                host: spec.host,
                port: spec.port,
            });
        }

        let scheme = parsed.scheme();
        if !matches!(scheme, "socks5" | "socks5h" | "http") {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                format!("unsupported proxy scheme: {scheme}"),
            ));
        }

        let host = parsed
            .host_str()
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "proxy host is missing"))?
            .trim_matches(['[', ']'])
            .to_owned();
        let port = parsed
            .port_or_known_default()
            .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "proxy port is missing"))?;

        let username = if parsed.username().is_empty() {
            None
        } else {
            Some(http_connect::percent_decode(parsed.username())?)
        };
        let password = match parsed.password() {
            Some(pw) => Some(http_connect::percent_decode(pw)?),
            None => None,
        };

        match scheme {
            "socks5" | "socks5h" => Ok(Self::Socks5 {
                host,
                port,
                username,
                password,
            }),
            "http" => {
                if !matches!(parsed.path(), "" | "/") || parsed.fragment().is_some() {
                    return Err(io::Error::new(
                        ErrorKind::InvalidInput,
                        "HTTP proxy URL cannot have a path or fragment",
                    ));
                }
                let http_only = parse_http_only_query(&parsed)?;
                Ok(Self::Http {
                    host,
                    port,
                    username,
                    password,
                    http_only,
                })
            }
            _ => unreachable!(),
        }
    }

    /// Formats this proxy configuration back into a URL understood by `ConnectionParams::proxy_url`.
    pub fn to_url(&self) -> String {
        match self {
            Self::Socks5 {
                host,
                port,
                username,
                password,
            } => format_auth_url(
                "socks5",
                host,
                *port,
                username.as_deref(),
                password.as_deref(),
                false,
            ),
            Self::Http {
                host,
                port,
                username,
                password,
                http_only,
            } => format_auth_url(
                "http",
                host,
                *port,
                username.as_deref(),
                password.as_deref(),
                *http_only,
            ),
            Self::MtProto { host, port, secret } => {
                let host_fmt = format_host(host);
                format!("mtproto://{secret}@{host_fmt}:{port}")
            }
        }
    }

    /// Returns `true` when this is an HTTP proxy configured for `http_only` mode.
    pub fn is_http_only(&self) -> bool {
        matches!(
            self,
            Self::Http {
                http_only: true,
                ..
            }
        )
    }

    /// Returns `true` when this is an MTProto proxy.
    pub fn is_mtproto(&self) -> bool {
        matches!(self, Self::MtProto { .. })
    }
}

pub(crate) fn parse_http_only_query(parsed: &url::Url) -> io::Result<bool> {
    let mut http_only = false;
    for (k, v) in parsed.query_pairs() {
        if k == "http_only" {
            http_only = match v.as_ref() {
                "1" | "true" | "yes" => true,
                "0" | "false" | "no" => false,
                _ => {
                    return Err(io::Error::new(
                        ErrorKind::InvalidInput,
                        "invalid http_only query parameter in HTTP proxy URL",
                    ));
                }
            };
        } else {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "HTTP proxy URL supports only the optional http_only query parameter",
            ));
        }
    }
    Ok(http_only)
}

fn format_host(host: &str) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_owned()
    }
}

fn format_auth_url(
    scheme: &str,
    host: &str,
    port: u16,
    username: Option<&str>,
    password: Option<&str>,
    http_only: bool,
) -> String {
    let host_fmt = format_host(host);
    let username = username.map(http_connect::percent_encode);
    let password = password.map(http_connect::percent_encode);
    let auth = match (username, password) {
        (Some(u), Some(p)) if !u.is_empty() || !p.is_empty() => format!("{u}:{p}@"),
        (Some(u), None) if !u.is_empty() => format!("{u}@"),
        (None, Some(p)) if !p.is_empty() => format!(":{p}@"),
        _ => String::new(),
    };
    let query = if http_only { "?http_only=1" } else { "" };
    format!("{scheme}://{auth}{host_fmt}:{port}{query}")
}

/// Measures the round-trip connect + handshake latency of `proxy` against `target`,
/// bounded by `timeout`.
pub async fn ping_proxy(
    proxy: &ProxyConfig,
    target: SocketAddr,
    timeout: Duration,
) -> io::Result<Duration> {
    let started = Instant::now();
    tokio::time::timeout(timeout, async {
        match proxy {
            ProxyConfig::Socks5 {
                host,
                port,
                username,
                password,
            } => {
                let proxy_addr = resolve_proxy_host(host, *port).await?;
                let stream = match username.as_deref() {
                    Some(user) if !user.is_empty() => {
                        tokio_socks::tcp::Socks5Stream::connect_with_password(
                            proxy_addr,
                            target,
                            user,
                            password.as_deref().unwrap_or(""),
                        )
                        .await
                    }
                    _ => tokio_socks::tcp::Socks5Stream::connect(proxy_addr, target).await,
                }
                .map_err(|err| io::Error::new(ErrorKind::ConnectionAborted, err))?;
                drop(stream);
                Ok::<(), io::Error>(())
            }
            ProxyConfig::Http {
                host,
                port,
                username,
                password,
                http_only,
            } => {
                let proxy_addr = resolve_proxy_host(host, *port).await?;
                let mut stream = TcpStream::connect(proxy_addr).await?;
                let _ = stream.set_nodelay(true);
                if !http_only {
                    let req = http_connect::build_request(
                        &target,
                        username.as_deref(),
                        password.as_deref(),
                    )?;
                    http_connect::handshake(&mut stream, &req).await?;
                }
                Ok(())
            }
            ProxyConfig::MtProto { host, port, secret } => {
                let spec = MtProxySpec {
                    host: host.clone(),
                    port: *port,
                    secret: MtProxySecret::parse(secret)?,
                };
                NetStream::connect_mtproxy(&spec).await?;
                Ok(())
            }
        }
    })
    .await
    .map_err(|_| io::Error::new(ErrorKind::TimedOut, "proxy ping timed out"))??;

    Ok(started.elapsed())
}

type FailoverHook = dyn Fn(&ProxyConfig, &ProxyConfig, &io::Error) + Send + Sync;

struct ProxyPoolState {
    proxies: Vec<ProxyConfig>,
    active: usize,
    on_failover: Option<Arc<FailoverHook>>,
}

/// Ordered pool of [`ProxyConfig`] entries with round-robin failover and an optional hook.
#[derive(Clone)]
pub struct ProxyPool {
    state: Arc<Mutex<ProxyPoolState>>,
}

impl fmt::Debug for ProxyPool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.state.lock() {
            Ok(state) => f
                .debug_struct("ProxyPool")
                .field("proxies", &state.proxies)
                .field("active", &state.active)
                .field("has_failover_hook", &state.on_failover.is_some())
                .finish(),
            Err(_) => f.write_str("ProxyPool(<poisoned>)"),
        }
    }
}

impl ProxyPool {
    /// Creates a pool from an ordered list of proxies.
    pub fn new(proxies: Vec<ProxyConfig>) -> Self {
        Self {
            state: Arc::new(Mutex::new(ProxyPoolState {
                proxies,
                active: 0,
                on_failover: None,
            })),
        }
    }

    /// Replaces all the proxies, of which the first one is used from now on.
    ///
    /// The pool can be the one of a running [`SenderPool`](crate::SenderPool), as all its clones are
    /// the same. Its connections don't change until
    /// [`SenderPoolHandle::reconnect`](crate::SenderPoolHandle::reconnect) is called. If there are
    /// none, it doesn't use a proxy unless `ConnectionParams::proxy_url` has one.
    pub fn replace(&self, proxies: Vec<ProxyConfig>) {
        let mut state = self.state.lock().unwrap();
        state.proxies = proxies;
        state.active = 0;
    }

    /// Attaches a failover callback invoked whenever [`Self::advance_on_error`] switches proxies.
    pub fn with_failover_hook<F>(self, hook: F) -> Self
    where
        F: Fn(&ProxyConfig, &ProxyConfig, &io::Error) + Send + Sync + 'static,
    {
        self.state.lock().unwrap().on_failover = Some(Arc::new(hook));
        self
    }

    /// Returns the number of configured proxies.
    pub fn len(&self) -> usize {
        self.state.lock().unwrap().proxies.len()
    }

    /// Returns `true` when the pool contains no proxies.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Returns the currently active proxy, if any.
    pub fn current(&self) -> Option<ProxyConfig> {
        let state = self.state.lock().unwrap();
        state.proxies.get(state.active).cloned()
    }

    /// Returns all proxies starting from the currently active index in rotation order.
    pub fn ordered_candidates(&self) -> Vec<ProxyConfig> {
        let state = self.state.lock().unwrap();
        if state.proxies.is_empty() {
            return Vec::new();
        }
        let n = state.proxies.len();
        (0..n)
            .map(|offset| state.proxies[(state.active + offset) % n].clone())
            .collect()
    }

    /// Advances to the next proxy after `err`, firing the failover hook if configured.
    /// Returns the newly selected proxy (or `None` when the pool has fewer than 2 entries).
    pub fn advance_on_error(&self, err: &io::Error) -> Option<ProxyConfig> {
        let (prev, next, hook) = {
            let mut state = self.state.lock().unwrap();
            if state.proxies.len() < 2 {
                return None;
            }
            let prev = state.proxies[state.active].clone();
            state.active = (state.active + 1) % state.proxies.len();
            let next = state.proxies[state.active].clone();
            (prev, next, state.on_failover.clone())
        };
        if let Some(hook) = hook {
            hook(&prev, &next, err);
        }
        Some(next)
    }
}
