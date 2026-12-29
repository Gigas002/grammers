// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use grammers_mtsender::{FileConnection, InvocationError, RpcError, SenderPoolFatHandle};
use grammers_tl_types as tl;
use tokio::sync::Mutex;

use super::{Client, ClientConfiguration, ClientInner};

/// Method implementations directly related with network connectivity.
impl Client {
    /// Creates and returns a new client instance upon successful connection to Telegram.
    ///
    /// If the session in the configuration did not have an authorization key, a new one
    /// will be created and the session will be saved with it.
    ///
    /// The connection will be initialized with the data from the input configuration.
    ///
    /// The [`grammers_mtsender::SenderPoolHandle`] does not keep a reference to the [`grammers_session::Session`]
    /// or `api_id`, but the [`grammers_mtsender::SenderPool`] itself does, so the latter is used as input to guarantee
    /// that the values are correctly shared between the pool and the client handles.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::sync::Arc;
    /// use grammers_client::Client;
    /// use grammers_session::storages::MemorySession; // avoid this storage outside tests!
    /// use grammers_mtsender::SenderPool;
    ///
    /// // Note: these are example values and are not actually valid.
    /// //       Obtain your own with the developer's phone at https://my.telegram.org.
    /// const API_ID: i32 = 932939;
    ///
    /// # async fn f() -> Result<(), Box<dyn std::error::Error>> {
    /// let session = Arc::new(MemorySession::default());
    /// let pool = SenderPool::new(Arc::clone(&session), API_ID);
    /// let client = Client::new(pool.handle);
    /// # Ok(())
    /// # }
    /// ```
    pub fn new(sender_pool: SenderPoolFatHandle) -> Self {
        Self::with_configuration(sender_pool, Default::default())
    }

    /// Like [`Self::new`] but with a custom [`ClientConfiguration`].
    pub fn with_configuration(
        sender_pool: SenderPoolFatHandle,
        configuration: ClientConfiguration,
    ) -> Self {
        // TODO Sender doesn't have a way to handle backpressure yet
        Self(Arc::new(ClientInner {
            session: sender_pool.session.clone(),
            api_id: sender_pool.api_id,
            handle: sender_pool.thin.clone(),
            auth_copied_to_dcs: Mutex::new(Vec::new()),
            downloads: AtomicUsize::new(0),
            uploads: AtomicUsize::new(0),
            #[cfg(feature = "cdn")]
            cdn_dcs_with_keys: Mutex::new(Vec::new()),
            configuration,
        }))
    }

    /// Invoke a raw API call. This directly sends the request to Telegram's servers.
    ///
    /// Using function definitions corresponding to a different layer is likely to cause the
    /// responses to the request to not be understood.
    ///
    /// <div class="warning">
    ///
    /// This method is **not** part of the stability guarantees of semantic
    /// versioning. It **may** break during *minor* version changes (but not on patch version
    /// changes). Use with care.
    ///
    /// </div>
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn f(client: grammers_client::Client) -> Result<(), Box<dyn std::error::Error>> {
    /// use grammers_tl_types as tl;
    ///
    /// dbg!(client.invoke(&tl::functions::Ping { ping_id: 0 }).await?);
    /// # Ok(())
    /// # }
    /// ```
    pub async fn invoke<R: tl::RemoteCall>(
        &self,
        request: &R,
    ) -> Result<R::Return, InvocationError> {
        let dc_id = self.0.session.home_dc_id()?;
        self.invoke_in_dc(dc_id, request).await
    }

    /// Like [`Self::invoke`], but in the specified DC.
    ///
    /// <div class="warning">
    ///
    /// This method is **not** part of the stability guarantees of semantic
    /// versioning. It **may** break during *minor* version changes (but not on patch version
    /// changes). Use with care.
    ///
    /// </div>
    pub async fn invoke_in_dc<R: tl::RemoteCall>(
        &self,
        dc_id: i32,
        request: &R,
    ) -> Result<R::Return, InvocationError> {
        self.0.handle.invoke_in_dc(dc_id, request).await
    }

    /// The connection for the next download, as they are used in turns.
    pub(crate) fn next_download_connection(&self) -> FileConnection {
        let connections = self.0.configuration.download_connections.max(1);
        FileConnection::Download(self.0.downloads.fetch_add(1, Ordering::Relaxed) % connections)
    }

    /// The connection for the next upload, or for a part of it.
    pub(crate) fn next_upload_connection(&self) -> FileConnection {
        let connections = self.0.configuration.upload_connections.max(1);
        FileConnection::Upload(self.0.uploads.fetch_add(1, Ordering::Relaxed) % connections)
    }

    /// Invokes a request in the datacenter where a file is, which may not know the account yet.
    ///
    /// If the file turns out to be in a different one, `dc_id` is changed to it, so that the
    /// following requests are sent to the right one.
    pub(crate) async fn invoke_in_file_dc<R: tl::RemoteCall>(
        &self,
        dc_id: &mut i32,
        connection: FileConnection,
        request: &R,
    ) -> Result<R::Return, InvocationError> {
        let mut unauthorized = 0;
        let mut migrated = false;
        loop {
            let handle = &self.0.handle;
            match handle.invoke_for_files(*dc_id, connection, request).await {
                // The second time, the authorization had been copied, but is no longer there.
                Err(InvocationError::Rpc(err))
                    if err.name == "AUTH_KEY_UNREGISTERED"
                        && unauthorized < 2
                        && *dc_id != self.0.session.home_dc_id()? =>
                {
                    self.copy_auth_to_dc(*dc_id, unauthorized != 0).await?;
                    unauthorized += 1;
                }
                Err(InvocationError::Rpc(RpcError {
                    code: 303,
                    value: Some(new_dc_id),
                    ..
                })) if !migrated => {
                    *dc_id = new_dc_id as i32;
                    migrated = true;
                }
                result => break result,
            }
        }
    }

    /// Signs in to another datacenter with the account of the home one.
    ///
    /// It's only done once per datacenter, unless it has to be done `again`.
    async fn copy_auth_to_dc(&self, target_dc_id: i32, again: bool) -> Result<(), InvocationError> {
        let mut auth_copied_to_dcs = self.0.auth_copied_to_dcs.lock().await;
        if again {
            auth_copied_to_dcs.retain(|&dc_id| dc_id != target_dc_id);
        }
        if auth_copied_to_dcs.contains(&target_dc_id) {
            return Ok(());
        }

        let tl::enums::auth::ExportedAuthorization::Authorization(exported_auth) = self
            .invoke(&tl::functions::auth::ExportAuthorization {
                dc_id: target_dc_id,
            })
            .await?;

        self.invoke_in_dc(
            target_dc_id,
            &tl::functions::auth::ImportAuthorization {
                id: exported_auth.id,
                bytes: exported_auth.bytes,
            },
        )
        .await?;

        auth_copied_to_dcs.push(target_dc_id);

        Ok(())
    }
}
