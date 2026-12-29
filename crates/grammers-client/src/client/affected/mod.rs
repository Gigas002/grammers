// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Requests that change a whole history, which Telegram only does in parts.

use grammers_mtsender::InvocationError;
use grammers_tl_types as tl;

use super::Client;

#[cfg(test)]
mod tests;

impl Client {
    /// Invokes a request until it has changed all the messages.
    ///
    /// Telegram changes some of them each time, and answers with how many are left.
    pub(crate) async fn invoke_for_all_messages<R>(
        &self,
        request: &R,
    ) -> Result<(), InvocationError>
    where
        R: tl::RemoteCall<Return = tl::enums::messages::AffectedHistory>,
    {
        loop {
            let tl::enums::messages::AffectedHistory::History(affected) =
                self.invoke(request).await?;
            if affected.offset <= 0 {
                break Ok(());
            }
        }
    }
}
