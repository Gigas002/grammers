// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Built-in [`crate::Session`] storages.
//!
//! Some may require certain features to be enabled. If none fit
//! your needs, you can also implement [`crate::Session`] yourself.

mod erased;
mod memory;
#[cfg(any(feature = "sqlite-storage", feature = "turso-storage"))]
mod sql_common;
#[cfg(feature = "sqlite-storage")]
mod sqlite;
#[cfg(feature = "turso-storage")]
mod turso;

#[cfg(test)]
mod tests;

pub use erased::{ErasedSession, erase};
#[cfg(feature = "encrypted-storage")]
pub use grammers_crypto::aead::{AeadError, SecretKey};
pub use memory::{MemorySession, MemorySessionError};
#[cfg(feature = "sqlite-storage")]
pub use sqlite::{SqliteSession, SqliteSessionError};
#[cfg(feature = "turso-storage")]
pub use turso::{TursoSession, TursoSessionError};
