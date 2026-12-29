// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddrV4, SocketAddrV6};
use std::num::NonZeroU32;
use std::ops::{ControlFlow, Deref};
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use std::{fmt, panic};

use grammers_mtproto::authentication::{CdnParams, RsaKey};
use grammers_mtproto::{MAX_REQUEST_SIZE, mtp, transport};
use grammers_session::Session;
use grammers_session::storages::{ErasedSession, erase};
use grammers_session::types::DcOption;
use grammers_session::updates::UpdatesLike;
use grammers_tl_types::{self as tl, Deserializable, enums};
use tokio::task::AbortHandle;
use tokio::{
    sync::{Mutex, OwnedMutexGuard, Semaphore, mpsc, oneshot},
    task::JoinSet,
    time::{sleep, sleep_until, timeout},
};
use tracing::{debug, info, warn};

use crate::configuration::{ConnectionParams, RetryContext, address_candidates};
use crate::errors::{InvocationError, ReadError};
use crate::sender::{connect_cdn, generate_random_id};
use crate::{Sender, ServerAddr, connect, connect_with_auth};

mod cdn;

use cdn::CdnDcs;

/// How long to wait after warning the user that the updates was dropped.
const UPDATES_DROPPED_LOG_COOLDOWN: Duration = Duration::from_secs(300);

type InvokeResponse = Vec<u8>;

type EncryptedSender = Sender<Box<dyn transport::Transport + Send>, mtp::Encrypted>;

/// After how long the connections that are only for files are closed, if nothing uses them.
const FILES_IDLE_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// Where a connection goes to. A datacenter of the CDN and another one can have the same identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Dc {
    id: i32,
    cdn: bool,
}

/// One of the connections to a datacenter which are only for files.
///
/// They are apart from the one for all other requests, so that those don't wait for the files. The
/// server doesn't send updates to them, and they are closed if they aren't used for 5 minutes.
///
/// There can be any amount of them, as every number is another connection. TDLib uses 2 of them to
/// download and 4 to upload, or 8 of each for the accounts with Telegram Premium.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileConnection {
    Download(usize),
    Upload(usize),
}

/// Which connection to use, unless there's none yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ConnectionKind {
    dc: Dc,
    /// If it's only for files.
    files: Option<FileConnection>,
}

enum Request {
    Invoke {
        kind: ConnectionKind,
        body: Vec<u8>,
        tx: oneshot::Sender<Result<InvokeResponse, InvocationError>>,
    },
    CheckRetry {
        error: InvocationError,
        fail_count: NonZeroU32,
        slept_so_far: Duration,
        tx: oneshot::Sender<ControlFlow<InvocationError, Duration>>,
    },
    Disconnect {
        dc_id: i32,
    },
    Reconnect,
    SetCdnKeys {
        dc_id: i32,
        keys: Vec<RsaKey>,
    },
    Quit,
}

struct Rpc {
    body: Vec<u8>,
    tx: oneshot::Sender<Result<InvokeResponse, InvocationError>>,
}

struct ConnectionInfo {
    kind: ConnectionKind,
    rpc_tx: mpsc::UnboundedSender<Rpc>,
    /// Whether another connection replaces it, which matters when `rpc_tx` is dropped.
    is_replaced: Arc<AtomicBool>,
    abort_handle: AbortHandle,
}

/// A fat [`SenderPoolHandle`] with additional metadata from its attached [`SenderPoolRunner`].
#[derive(Clone)]
pub struct SenderPoolFatHandle {
    /// The inner thin handle that self can be derefed into.
    ///
    /// The rest of fields can be dropped if they are no longer needed.
    pub thin: SenderPoolHandle,
    /// The session in use by the attached [`SenderPoolRunner`].
    ///
    /// The runner will read and persist datacenter options in it.
    pub session: Arc<ErasedSession>,
    /// Developer's [Application Identifier](https://core.telegram.org/myapp).
    ///
    /// The [`SenderPoolRunner`] will make use of this value when it needs
    /// to invoke [`tl::functions::InitConnection`] after creating a new connection.
    pub api_id: i32,
}

/// Cheaply cloneable handle to interact with its [`SenderPoolRunner`].
#[derive(Clone)]
pub struct SenderPoolHandle(mpsc::UnboundedSender<Request>);

/// Builder to configure the runner to drive I/O and linked handles.
pub struct SenderPool {
    /// The single mutable instance responsible for driving I/O.
    ///
    /// Connections are created on-demand, so any errors while the pool
    /// is running can only be retrieved with one of the [`SenderPool::handle`]s.
    pub runner: SenderPoolRunner,
    /// Starting fat handle attached to the [`SenderPool::runner`].
    ///
    /// Handles are the only way to interact with the runner once it's running.
    pub handle: SenderPoolFatHandle,
    /// The single mutable channel through which updates received
    /// from the network by the [`SenderPool::runner`] are delivered.
    ///
    /// Update handling must be processed in a sequential manner,
    /// so this is a separate instance with no way to clone it.
    pub updates: mpsc::Receiver<UpdatesLike>,
}

/// Manages and runs a pool of zero or more [`Sender`]s.
///
/// Use [`SenderPool::new`] to create an instance of this type and associated channels.
pub struct SenderPoolRunner {
    connector: Arc<Connector>,
    request_rx: mpsc::UnboundedReceiver<Request>,
    updates_tx: mpsc::Sender<UpdatesLike>,
    connections: Vec<ConnectionInfo>,
    connection_pool: JoinSet<()>,
}

/// What the tasks of the connections need to connect to a datacenter.
struct Connector {
    session: Arc<ErasedSession>,
    api_id: i32,
    connection_params: ConnectionParams,
    cdn_dcs: CdnDcs,
    /// Held while generating the authorization key of each datacenter, so that all its connections
    /// have the same one. The account is only signed in with one of them.
    key_locks: std::sync::Mutex<HashMap<Dc, Arc<Mutex<()>>>>,
    /// Held while saving datacenter options, as this reads them first and connections are made
    /// at the same time.
    save_lock: Mutex<()>,
}

impl Deref for SenderPoolFatHandle {
    type Target = SenderPoolHandle;

    fn deref(&self) -> &Self::Target {
        &self.thin
    }
}

impl SenderPoolHandle {
    /// Communicate with the running [`SenderPoolRunner`] instance
    /// to invoke the request in the specified datacenter.
    pub async fn invoke_in_dc<R: tl::RemoteCall>(
        &self,
        dc_id: i32,
        request: &R,
    ) -> Result<R::Return, InvocationError> {
        self.do_invoke_in_dc(dc_id, request.to_bytes())
            .await
            .and_then(|body| R::Return::from_bytes(&body).map_err(|e| e.into()))
    }

    /// Like [`Self::invoke_in_dc`], but with one of the connections which are only for files.
    ///
    /// They are signed in if the datacenter is, as they have the same authorization key.
    pub async fn invoke_for_files<R: tl::RemoteCall>(
        &self,
        dc_id: i32,
        connection: FileConnection,
        request: &R,
    ) -> Result<R::Return, InvocationError> {
        let kind = ConnectionKind {
            dc: Dc {
                id: dc_id,
                cdn: false,
            },
            files: Some(connection),
        };
        let body = self.invoke_with_retries(kind, request.to_bytes()).await?;
        Ok(R::Return::from_bytes(&body)?)
    }

    /// Like [`Self::invoke_for_files`], but in a datacenter of Telegram's CDN.
    ///
    /// They only answer to the requests to download files and to generate them again, and only
    /// after [`Self::set_cdn_keys`]. Their addresses are known after connecting to any other
    /// datacenter, or the result is [`InvocationError::InvalidDc`].
    ///
    /// These connections don't include information about the user or the device.
    pub async fn invoke_in_cdn<R: tl::RemoteCall>(
        &self,
        dc_id: i32,
        connection: FileConnection,
        request: &R,
    ) -> Result<R::Return, InvocationError> {
        let kind = ConnectionKind {
            dc: Dc {
                id: dc_id,
                cdn: true,
            },
            files: Some(connection),
        };
        let body = self.invoke_with_retries(kind, request.to_bytes()).await?;
        Ok(R::Return::from_bytes(&body)?)
    }

    /// Communicate with the running [`SenderPoolRunner`] instance
    /// to invoke the serialized request body in the specified datacenter.
    pub async fn raw_invoke_in_dc(
        &self,
        dc_id: i32,
        body: Vec<u8>,
    ) -> Result<InvokeResponse, InvocationError> {
        self.raw_invoke(ConnectionKind::for_requests(dc_id), body)
            .await
    }

    async fn raw_invoke(
        &self,
        kind: ConnectionKind,
        body: Vec<u8>,
    ) -> Result<InvokeResponse, InvocationError> {
        if body.len() > MAX_REQUEST_SIZE {
            return Err(InvocationError::Dropped("request body is too large"));
        }
        if body.len() < 4 || !body.len().is_multiple_of(4) {
            return Err(InvocationError::Dropped(
                "request body is not a serialized request",
            ));
        }

        let (tx, rx) = oneshot::channel();
        self.0
            .send(Request::Invoke { kind, body, tx })
            .map_err(|_| InvocationError::Dropped("SenderPoolRunner was dropped at send"))?;
        rx.await
            .map_err(|_| InvocationError::Dropped("SenderPoolRunner was dropped during receive"))?
    }

    /// Communicate with the running [`SenderPoolRunner`] instance
    /// to drop any active connections to the given datacenter.
    ///
    /// Has no effect if there was no connection to the datacenter.
    ///
    /// This is useful after datacenter migrations during sign in,
    /// when the old connection is known to not be needed anymore.
    pub fn disconnect_from_dc(&self, dc_id: i32) -> bool {
        self.0.send(Request::Disconnect { dc_id }).is_ok()
    }

    /// Communicate with the running [`SenderPoolRunner`] instance to close all the connections.
    ///
    /// The next request to each datacenter connects to it again, and the requests without an answer
    /// fail with an I/O error, so the retry policy can send them again. Updates aren't lost.
    ///
    /// This is useful after changing the proxies, or if the device is in another network.
    pub fn reconnect(&self) -> bool {
        self.0.send(Request::Reconnect).is_ok()
    }

    /// Communicate with the running [`SenderPoolRunner`] instance to replace the keys
    /// that a datacenter of Telegram's CDN can use to prove its identity.
    ///
    /// They're in the response to [`tl::functions::help::GetCdnConfig`], and can be read with
    /// [`RsaKey::from_pem`].
    pub fn set_cdn_keys(&self, dc_id: i32, keys: Vec<RsaKey>) -> bool {
        self.0.send(Request::SetCdnKeys { dc_id, keys }).is_ok()
    }

    /// Communicate with the running [`SenderPoolRunner`] instance
    /// to drop all active connections and gracefully stop running.
    pub fn quit(&self) -> bool {
        self.0.send(Request::Quit).is_ok()
    }

    /// do [`Self::raw_invoke_in_dc`] with [`Self::check_retry`]
    pub(crate) async fn do_invoke_in_dc(
        &self,
        dc_id: i32,
        request_body: Vec<u8>,
    ) -> Result<Vec<u8>, InvocationError> {
        self.invoke_with_retries(ConnectionKind::for_requests(dc_id), request_body)
            .await
    }

    async fn invoke_with_retries(
        &self,
        kind: ConnectionKind,
        request_body: Vec<u8>,
    ) -> Result<Vec<u8>, InvocationError> {
        let mut fail_count = NonZeroU32::new(1).unwrap();
        let mut slept_so_far = Duration::default();

        loop {
            match self.raw_invoke(kind, request_body.clone()).await {
                Ok(response) => break Ok(response),
                Err(e) => {
                    let error_info = format!("{}", e);
                    match self.check_retry(e, fail_count, slept_so_far).await {
                        ControlFlow::Continue(delay) => {
                            info!(?delay, "sleeping on {} before retrying", error_info);
                            sleep(delay).await;
                            fail_count = fail_count.saturating_add(1);
                            slept_so_far += delay;
                            continue;
                        }
                        ControlFlow::Break(final_error) => break Err(final_error),
                    }
                }
            }
        }
    }

    /// Communicate with the running [`SenderPoolRunner`] instance
    /// to check whether the request needs to retry.
    async fn check_retry(
        &self,
        error: InvocationError,
        fail_count: NonZeroU32,
        slept_so_far: Duration,
    ) -> ControlFlow<InvocationError, Duration> {
        let (tx, rx) = oneshot::channel();
        if self
            .0
            .send(Request::CheckRetry {
                error,
                fail_count,
                slept_so_far,
                tx,
            })
            .is_err()
        {
            return ControlFlow::Break(InvocationError::Dropped(
                "SenderPoolRunner was dropped during retry at send",
            ));
        }

        match rx.await {
            Ok(flow) => flow,
            Err(_) => ControlFlow::Break(InvocationError::Dropped(
                "SenderPooLRunner was dropped during retry during receive",
            )),
        }
    }
}

impl SenderPool {
    /// Creates a new sender pool instance with default configuration,
    /// attached to the given session and using the provided
    /// [Application Identifier](https://core.telegram.org/myapp)
    /// belonging to the developer.
    ///
    /// Session instance **should not** be reused by multiple pools at the same time.
    /// The session instance will only be used to query datacenter options and persist
    /// any permanent Authorization Keys generated for previously-unconncected datacenters.
    pub fn new<S>(session: Arc<S>, api_id: i32) -> Self
    where
        S: Session + Sized,
        S::Error: std::error::Error + Send + Sync + 'static,
    {
        Self::with_configuration(session, api_id, Default::default())
    }

    /// Creates a new sender pool with non-[`ConnectionParams::default`] configuration.
    pub fn with_configuration<S>(
        session: Arc<S>,
        api_id: i32,
        connection_params: ConnectionParams,
    ) -> Self
    where
        S: Session + Sized,
        S::Error: std::error::Error + Send + Sync + 'static,
    {
        let session = erase(session);
        let (request_tx, request_rx) = mpsc::unbounded_channel();
        // One more than what was asked for, which is reserved to notify that the home connection
        // closed. Losing that one would mean not receiving updates until the next request.
        let (updates_tx, updates_rx) = mpsc::channel(
            connection_params
                .updates_channel_capacity
                .get()
                .saturating_add(1)
                .min(Semaphore::MAX_PERMITS),
        );

        Self {
            runner: SenderPoolRunner {
                connector: Arc::new(Connector {
                    session: Arc::clone(&session),
                    api_id,
                    connection_params,
                    cdn_dcs: CdnDcs::default(),
                    key_locks: Default::default(),
                    save_lock: Mutex::new(()),
                }),
                request_rx,
                updates_tx,
                connections: Vec::new(),
                connection_pool: JoinSet::new(),
            },
            handle: SenderPoolFatHandle {
                thin: SenderPoolHandle(request_tx),
                session: Arc::clone(&session),
                api_id,
            },
            updates: updates_rx,
        }
    }
}

impl SenderPoolRunner {
    /// Run the sender pool until [`SenderPoolHandle::quit`] is called or the returned future is dropped.
    ///
    /// Connections will be initiated on-demand whenever the first request to a datacenter is made.
    pub async fn run(mut self) {
        loop {
            tokio::select! {
                biased;
                completion = self.connection_pool.join_next(), if !self.connection_pool.is_empty() => {
                    if let Err(err) = completion.unwrap()
                        && let Ok(reason) = err.try_into_panic()
                    {
                        panic::resume_unwind(reason);
                    }
                    self.connections
                        .retain(|connection| !connection.abort_handle.is_finished());
                }
                request = self.request_rx.recv() => {
                    let flow = if let Some(request) = request {
                        self.process_request(request).await
                    } else {
                        ControlFlow::Break(())
                    };
                    match flow {
                        ControlFlow::Continue(_) => continue,
                        ControlFlow::Break(_) => break,
                    }
                }
            }
        }

        self.connections.clear(); // drop all channels to cause the `run_sender` loops to stop
        self.connection_pool.join_all().await;
    }

    async fn process_request(&mut self, request: Request) -> ControlFlow<()> {
        match request {
            Request::Invoke { kind, mut body, tx } => {
                if kind.dc.cdn {
                    let Connector {
                        api_id,
                        connection_params,
                        ..
                    } = &*self.connector;
                    body = cdn::with_anonymous_header(&body, *api_id, connection_params);
                    if body.len() > MAX_REQUEST_SIZE {
                        let error = InvocationError::Dropped("request body is too large");
                        let _ = tx.send(Err(error));
                        return ControlFlow::Continue(());
                    }
                }
                let mut rpc = Rpc { body, tx };
                if let Some(connection) = self
                    .connections
                    .iter()
                    .find(|connection| connection.kind == kind && !connection.rpc_tx.is_closed())
                {
                    match connection.rpc_tx.send(rpc) {
                        Ok(()) => return ControlFlow::Continue(()),
                        // It closed just now, so the request is for the next connection.
                        Err(mpsc::error::SendError(unsent)) => rpc = unsent,
                    }
                }
                self.start_connection(kind, rpc);
                ControlFlow::Continue(())
            }
            Request::CheckRetry {
                error,
                fail_count,
                slept_so_far,
                tx,
            } => {
                let retry_context = RetryContext {
                    fail_count,
                    slept_so_far,
                    error,
                };
                let flow = match self
                    .connector
                    .connection_params
                    .retry_policy
                    .should_retry(&retry_context)
                {
                    ControlFlow::Continue(delay) => ControlFlow::Continue(delay),
                    ControlFlow::Break(()) => ControlFlow::Break(retry_context.error),
                };
                let _ = tx.send(flow);
                ControlFlow::Continue(())
            }
            Request::Disconnect { dc_id } => {
                self.connections.retain(|connection| {
                    if connection.kind.dc.id == dc_id {
                        connection.abort_handle.abort();
                        false
                    } else {
                        true
                    }
                });
                ControlFlow::Continue(())
            }
            Request::Reconnect => {
                for connection in self.connections.drain(..) {
                    connection.is_replaced.store(true, Ordering::Release);
                }
                ControlFlow::Continue(())
            }
            Request::SetCdnKeys { dc_id, keys } => {
                self.connector.cdn_dcs.set_rsa_keys(dc_id, keys);
                ControlFlow::Continue(())
            }
            Request::Quit => ControlFlow::Break(()),
        }
    }

    /// Connecting can take long or never finish, so it's also done in the connection's own task.
    /// Otherwise, a single datacenter could stop the requests to all of them.
    fn start_connection(&mut self, kind: ConnectionKind, rpc: Rpc) {
        let (rpc_tx, rpc_rx) = mpsc::unbounded_channel();
        let updates_tx = if kind.files.is_some() {
            // They have none to send, so nobody receives them.
            mpsc::channel(1).0
        } else {
            self.updates_tx.clone()
        };
        let is_replaced = Arc::new(AtomicBool::new(false));
        let abort_handle = self.connection_pool.spawn(run_connection(
            Arc::clone(&self.connector),
            kind,
            vec![rpc],
            rpc_rx,
            updates_tx,
            Arc::clone(&is_replaced),
        ));
        self.connections.push(ConnectionInfo {
            kind,
            rpc_tx,
            is_replaced,
            abort_handle,
        });
    }
}

impl ConnectionKind {
    /// The one for everything except files.
    fn for_requests(dc_id: i32) -> Self {
        Self {
            dc: Dc {
                id: dc_id,
                cdn: false,
            },
            files: None,
        }
    }
}

impl Connector {
    /// Connects to a datacenter, and returns whether updates from the home datacenter come from it.
    async fn connect(
        &self,
        kind: ConnectionKind,
    ) -> Result<(EncryptedSender, bool), InvocationError> {
        let dc = kind.dc;
        let (dc_option, rsa_keys) = self.dc_option(dc)?;
        let mut key_guard = None;
        let (sender, dc_options) = self
            .connect_sender(kind, &dc_option, &rsa_keys, &mut key_guard)
            .await?;

        // The guard is held until the key is saved, or others would generate one too.
        if dc.cdn {
            self.cdn_dcs
                .set_auth_key(dc.id, sender.auth_key(), Instant::now());
            return Ok((sender, false));
        }
        self.save_connection(dc_option, sender.auth_key(), &dc_options)
            .await?;
        let is_home = kind.files.is_none() && dc.id == self.session.home_dc_id()?;
        Ok((sender, is_home))
    }

    /// What's known about a datacenter, and the keys to prove its identity if it's of the CDN.
    fn dc_option(&self, dc: Dc) -> Result<(DcOption, Arc<[RsaKey]>), InvocationError> {
        if dc.cdn {
            self.cdn_dcs.get(dc.id, Instant::now())
        } else {
            let dc_option = self.session.dc_option(dc.id)?;
            dc_option.map(|dc_option| (dc_option, Arc::default()))
        }
        .ok_or(InvocationError::InvalidDc)
    }

    /// Waits until no other connection is generating an authorization key for the datacenter, and
    /// returns the one that there is then.
    async fn lock_auth_key(
        &self,
        dc: Dc,
        guard: &mut Option<OwnedMutexGuard<()>>,
    ) -> Result<Option<[u8; 256]>, InvocationError> {
        if guard.is_none() {
            let lock = Arc::clone(self.key_locks.lock().unwrap().entry(dc).or_default());
            *guard = Some(lock.lock_owned().await);
        }
        Ok(self.dc_option(dc)?.0.auth_key)
    }

    /// The first request of a connection.
    fn init_connection<Q: tl::RemoteCall>(
        &self,
        query: Q,
    ) -> tl::functions::InvokeWithLayer<tl::functions::InitConnection<Q>> {
        tl::functions::InvokeWithLayer {
            layer: tl::LAYER,
            query: tl::functions::InitConnection {
                api_id: self.api_id,
                device_model: self.connection_params.device_model.clone(),
                system_version: self.connection_params.system_version.clone(),
                app_version: self.connection_params.app_version.clone(),
                system_lang_code: self.connection_params.system_lang_code.clone(),
                lang_pack: "".into(),
                lang_code: self.connection_params.lang_code.clone(),
                proxy: None,
                params: None,
                query,
            },
        }
    }

    /// Connects to a datacenter, and returns the ones in its configuration.
    ///
    /// The guard is set if there wasn't an authorization key that worked.
    async fn connect_sender(
        &self,
        kind: ConnectionKind,
        dc_option: &DcOption,
        cdn_keys: &[RsaKey],
        key_guard: &mut Option<OwnedMutexGuard<()>>,
    ) -> Result<(EncryptedSender, Vec<enums::DcOption>), InvocationError> {
        let addresses = address_candidates(
            dc_option,
            self.connection_params.use_ipv6,
            self.connection_params.ipv6_fallback,
        );

        #[cfg(feature = "proxy")]
        let proxy_candidates: Vec<Option<String>> = if let Some(pool) =
            self.connection_params.proxy_pool.as_ref()
            && !pool.is_empty()
        {
            pool.ordered_candidates()
                .into_iter()
                .map(|p| Some(p.to_url()))
                .collect()
        } else {
            vec![self.connection_params.proxy_url.clone()]
        };
        #[cfg(not(feature = "proxy"))]
        let proxy_candidates: Vec<Option<String>> = vec![None];

        let mut last_io_err: Option<std::io::Error> = None;
        #[allow(unused_variables)]
        for proxy_opt in &proxy_candidates {
            let make_transport =
                || -> Result<Box<dyn transport::Transport + Send>, InvocationError> {
                    #[cfg(feature = "proxy")]
                    if let Some(proxy) = proxy_opt.as_deref()
                        && crate::net::mtproxy::is_mtproxy_url(proxy)
                    {
                        return crate::net::mtproxy::transport_for_proxy(
                            proxy,
                            dc_option.id as i16,
                        )
                        .map_err(InvocationError::Io);
                    }
                    Ok((self.connection_params.transport)())
                };

            for &address in &addresses {
                #[cfg(feature = "proxy")]
                let addr = || {
                    if let Some(proxy) = proxy_opt.clone() {
                        ServerAddr::Proxied { address, proxy }
                    } else {
                        ServerAddr::Tcp { address }
                    }
                };
                #[cfg(not(feature = "proxy"))]
                let addr = || ServerAddr::Tcp { address };

                let connect_with_new_key = async || {
                    let transport = make_transport()?;
                    if !kind.dc.cdn {
                        return connect(transport, addr()).await;
                    }
                    let params = CdnParams {
                        keys: cdn_keys,
                        dc_id: dc_option.id,
                        expires_in: cdn::KEY_EXPIRES_IN,
                    };
                    connect_cdn(transport, addr(), params).await
                };
                let init = async |sender: &mut EncryptedSender| {
                    if kind.dc.cdn {
                        // They don't answer to the other one. This also tells if the key is known.
                        let ping_id = generate_random_id();
                        sender.invoke(&tl::functions::Ping { ping_id }).await?;
                        return Ok(Vec::new());
                    }
                    let query = tl::functions::help::GetConfig {};
                    let enums::Config::Config(config) = if kind.files.is_some() {
                        let query = tl::functions::InvokeWithoutUpdates { query };
                        sender.invoke(&self.init_connection(query)).await?
                    } else {
                        sender.invoke(&self.init_connection(query)).await?
                    };
                    Ok(config.dc_options)
                };

                let attempt = async {
                    let mut unknown_key = None;
                    let mut auth_key = dc_option.auth_key;
                    loop {
                        if auth_key == unknown_key {
                            // Another connection may have generated it already.
                            auth_key = self.lock_auth_key(kind.dc, key_guard).await?;
                            auth_key = auth_key.filter(|_| auth_key != unknown_key);
                        }
                        let mut sender = match auth_key {
                            Some(auth_key) => {
                                connect_with_auth(make_transport()?, addr(), auth_key).await?
                            }
                            None => connect_with_new_key().await?,
                        };
                        match init(&mut sender).await {
                            Err(InvocationError::Transport(transport::Error::BadStatus {
                                status: 404,
                            })) if auth_key.is_some() => unknown_key = auth_key,
                            result => return Ok((sender, result?)),
                        }
                    }
                };

                let connect_timeout = self.connection_params.connect_timeout;
                match timeout(connect_timeout, attempt).await {
                    Ok(Err(InvocationError::Io(io_err))) => last_io_err = Some(io_err),
                    Ok(result) => return result,
                    Err(_) => {
                        last_io_err = Some(std::io::Error::new(
                            std::io::ErrorKind::TimedOut,
                            "the datacenter took too long to answer",
                        ));
                    }
                }
            }

            #[cfg(feature = "proxy")]
            if let (Some(pool), Some(err)) = (
                self.connection_params.proxy_pool.as_ref(),
                last_io_err.as_ref(),
            ) {
                let _ = pool.advance_on_error(err);
            }
        }

        Err(InvocationError::Io(last_io_err.unwrap_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotConnected,
                "failed to connect to datacenter",
            )
        })))
    }

    /// Remember the authorization key of a connection, and then the server's configuration, which
    /// can have a new address for the same datacenter.
    async fn save_connection(
        &self,
        mut dc_option: DcOption,
        auth_key: [u8; 256],
        dc_options: &[tl::enums::DcOption],
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let _guard = self.save_lock.lock().await;
        dc_option.auth_key = Some(auth_key);
        self.session.set_dc_option(&dc_option).await?;
        self.update_dc_options(dc_options).await
    }

    /// Remember the addresses of the datacenters in the server's configuration.
    async fn update_dc_options(
        &self,
        dc_options: &[tl::enums::DcOption],
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        for option in dc_options
            .iter()
            .map(|tl::enums::DcOption::Option(option)| option)
            .filter(|option| !option.media_only && !option.tcpo_only)
            .filter(|option| option.r#static || option.cdn)
        {
            let known = if option.cdn {
                self.cdn_dcs.address(option.id)
            } else {
                self.session.dc_option(option.id)?
            };
            let mut dc_option = known.unwrap_or_else(|| DcOption {
                id: option.id,
                ipv4: SocketAddrV4::new(Ipv4Addr::from_bits(0), 0),
                ipv6: SocketAddrV6::new(Ipv6Addr::from_bits(0), 0, 0, 0),
                auth_key: None,
            });
            if option.ipv6 {
                let Ok(ip) = option.ip_address.parse() else {
                    warn!(?option, "ignoring datacenter with an invalid IPv6 address");
                    continue;
                };
                dc_option.ipv6 = SocketAddrV6::new(ip, option.port as _, 0, 0);
            } else {
                let Ok(ip) = option.ip_address.parse() else {
                    warn!(?option, "ignoring datacenter with an invalid IPv4 address");
                    continue;
                };
                dc_option.ipv4 = SocketAddrV4::new(ip, option.port as _);
                if dc_option.ipv6.ip().to_bits() == 0 {
                    dc_option.ipv6 = SocketAddrV6::new(
                        dc_option.ipv4.ip().to_ipv6_mapped(),
                        dc_option.ipv4.port(),
                        0,
                        0,
                    )
                }
            }
            if option.cdn {
                self.cdn_dcs.set_address(dc_option);
            } else {
                self.session.set_dc_option(&dc_option).await?;
            }
        }
        Ok(())
    }
}

/// Counts the updates dropped because the channel is full, to not log each one of them.
#[derive(Default)]
struct DroppedUpdates {
    count: usize,
    last_log: Option<Instant>,
}

impl DroppedUpdates {
    /// Counts one more, and returns how many were dropped since the last time if it's time to log.
    fn record(&mut self, now: Instant) -> Option<usize> {
        self.count += 1;
        if self
            .last_log
            .is_some_and(|last| now.duration_since(last) < UPDATES_DROPPED_LOG_COOLDOWN)
        {
            return None;
        }
        self.last_log = Some(now);
        Some(std::mem::take(&mut self.count))
    }
}

/// Connects to a datacenter and runs the connection until it fails, or until the pool drops it.
async fn run_connection(
    connector: Arc<Connector>,
    kind: ConnectionKind,
    mut queued: Vec<Rpc>,
    mut rpc_rx: mpsc::UnboundedReceiver<Rpc>,
    updates: mpsc::Sender<UpdatesLike>,
    is_replaced: Arc<AtomicBool>,
) {
    let mut connecting = pin!(connector.connect(kind));
    let result = loop {
        tokio::select! {
            result = &mut connecting => break result,
            rpc = rpc_rx.recv() => match rpc {
                Some(rpc) => queued.push(rpc),
                None if is_replaced.load(Ordering::Acquire) => break Err(replaced_error().into()),
                None => return,
            },
        }
    };

    match result {
        Ok((mut sender, home_sender)) => {
            for rpc in queued {
                sender.enqueue_body(rpc.body, rpc.tx);
            }
            let idle_timeout = kind.files.map(|_| FILES_IDLE_TIMEOUT);
            run_sender(
                sender,
                rpc_rx,
                updates,
                home_sender,
                idle_timeout,
                is_replaced,
            )
            .await;
        }
        Err(error) => fail_requests(queued, rpc_rx, error).await,
    }
}

/// Answers the requests of a connection that failed, including the ones still in its channel.
async fn fail_requests(
    mut queued: Vec<Rpc>,
    mut rpc_rx: mpsc::UnboundedReceiver<Rpc>,
    error: InvocationError,
) {
    rpc_rx.close();
    while let Some(rpc) = rpc_rx.recv().await {
        queued.push(rpc);
    }
    for rpc in queued {
        let _ = rpc.tx.send(Err(error.duplicate()));
    }
}

/// Why the requests of a connection fail when the pool replaces it.
fn replaced_error() -> ReadError {
    ReadError::Io(std::io::Error::new(
        std::io::ErrorKind::ConnectionAborted,
        "asked to connect again",
    ))
}

async fn run_sender(
    mut sender: EncryptedSender,
    mut rpc_rx: mpsc::UnboundedReceiver<Rpc>,
    updates: mpsc::Sender<UpdatesLike>,
    home_sender: bool,
    idle_timeout: Option<Duration>,
    is_replaced: Arc<AtomicBool>,
) {
    let mut dropped = DroppedUpdates::default();
    let mut updates_closed = false;
    let closed_permit = if home_sender {
        updates.clone().try_reserve_owned().ok()
    } else {
        None
    };

    let mut last_used = Instant::now();
    let mut closing = false;
    let error = loop {
        if !sender.is_idle() {
            last_used = Instant::now();
        } else if closing {
            return;
        }
        let idle_until = idle_timeout
            .filter(|_| !closing)
            .map(|timeout| last_used + timeout);
        tokio::select! {
            step = sender.step() => match step {
                Ok(all_new_updates) => {
                    if updates_closed {
                        continue;
                    }
                    for new_updates in all_new_updates {
                        if let Err(e) = updates.try_send(new_updates) {
                            match e {
                                mpsc::error::TrySendError::Full(_) => {
                                    if let Some(dropped_count) = dropped.record(Instant::now()) {
                                        warn!(
                                            capacity = updates.max_capacity(),
                                            dropped_count,
                                            "updates channel full",
                                        );
                                    }
                                }
                                mpsc::error::TrySendError::Closed(_) => {
                                    debug!("updates channel closed, stopping update forwarding");
                                    updates_closed = true;
                                    break;
                                }
                            }
                        }
                    }
                },
                Err(error) => break error,
            },
            rpc = rpc_rx.recv(), if !closing => match rpc {
                Some(rpc) => sender.enqueue_body(rpc.body, rpc.tx),
                None if is_replaced.load(Ordering::Acquire) => {
                    let error = replaced_error();
                    sender.fail_requests(&error);
                    break error;
                }
                None => return,
            },
            () = sleep_until_some(idle_until) => {
                // The pool makes another connection for the next request, but it may have sent one
                // just now.
                rpc_rx.close();
                while let Some(rpc) = rpc_rx.recv().await {
                    sender.enqueue_body(rpc.body, rpc.tx);
                }
                closing = true;
            }
        }
    };

    if let Some(permit) = closed_permit {
        permit.send(UpdatesLike::ConnectionClosed);
    } else if home_sender {
        // Can only fail if the notice of another connection is there already.
        let _ = updates.try_send(UpdatesLike::ConnectionClosed);
    }
    // The sender only failed the requests it was given.
    fail_requests(Vec::new(), rpc_rx, error.into()).await;
}

/// Never finishes if there's nothing to wait for.
async fn sleep_until_some(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => sleep_until(deadline.into()).await,
        None => std::future::pending().await,
    }
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invoke { kind, body, tx } => f
                .debug_struct("Invoke")
                .field("kind", kind)
                .field(
                    "request",
                    &body[..4]
                        .try_into()
                        .map(|constructor_id| tl::name_for_id(u32::from_le_bytes(constructor_id)))
                        .unwrap_or("?"),
                )
                .field("tx", tx)
                .finish(),
            Self::CheckRetry {
                error,
                fail_count,
                slept_so_far,
                tx,
            } => f
                .debug_struct("CheckRetry")
                .field("error", error)
                .field("fail_count", fail_count)
                .field("slept_so_far", slept_so_far)
                .field("tx", tx)
                .finish(),
            Self::Disconnect { dc_id } => {
                f.debug_struct("Disconnect").field("dc_id", dc_id).finish()
            }
            Self::Reconnect => write!(f, "Reconnect"),
            Self::SetCdnKeys { dc_id, keys } => f
                .debug_struct("SetCdnKeys")
                .field("dc_id", dc_id)
                .field("keys", keys)
                .finish(),
            Self::Quit => write!(f, "Quit"),
        }
    }
}

#[cfg(test)]
mod tests;
