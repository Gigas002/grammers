# Change Log

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](http://keepachangelog.com/) and this project adheres to [Semantic Versioning](http://semver.org/).

## [Unreleased]

### Added

- Workspace layout under `crates/` matching `rust-template`, with `scripts/{gates.sh,check_crates.py,stress.sh,coverage.sh,measure.py}`, `crates/README.md`, `deny.toml`, `.typos.toml`, `docs/{ARCHITECTURE.md,DECISIONS.md,AUDIT.md}`, and GitHub Actions workflows.
- `grammers-crypto::dh`: constant-time modular exponentiation and DH prime/safety checks on `crypto-bigint 0.7` and `crypto-primes 0.7` (`Flavor::Safe`).
- `grammers-crypto::ObfuscatedCipher::with_secret` using an encrypt-only `Aes256Enc` key schedule.
- `grammers-mtproto::transport::PaddedIntermediate` and `Obfuscated::with_secret` for MTProto proxy obfuscation.
- `grammers-session`: `SqliteSession` backed by `rusqlite` (system `libsqlite3`, WAL mode, Unix `0600` perms) and optional `TursoSession` (`--features turso-storage`) with a shared cold-reopen persistence test suite.
- `grammers-mtsender`: HTTP `CONNECT` proxy (plain + Basic auth + 407 handling) and MTProto proxy (`mtproto://`, `mtproxy://`, `mtp://`, `tg://proxy` for 16-byte standard and `dd`-prefixed padded secrets) with offline TCP loopback tests.
- Offline crypto negative test vectors, production RSA key vector, DH handshake rejection checks, and loopback disconnect/reconnect tests.
- Unit test suites for `grammers-crypto::{dh,aes}`, `grammers-mtsender::{net::{http_connect,mtproxy},configuration}`, and `grammers-session::peer`.
- `grammers-crypto::aead` (opt-in `aead` Cargo feature): `ChaCha20-Poly1305` sealed envelope encryption (`EnvelopeFormat`, `SecretKey` with redacted `Debug`, domain-separated SHA-256 KDF, random 96-bit nonces, `Zeroizing` key and plaintext buffers).
- `grammers-session` (opt-in `encrypted-storage` Cargo feature): `open_encrypted`, `rotate_encryption_key`, and `is_encrypted` on both `SqliteSession` and `TursoSession` encrypting persisted MTProto auth keys and peer access hashes at rest with automatic in-place legacy migration and redacted `Debug`.
- `grammers-mtsender` / `grammers-client` (opt-in `scheduler` Cargo feature): 3-lane priority `RequestScheduler` (`Interactive` > `Media` > `Background`), structured `RpcFailureKind` classification, per-method and global cooldown enforcement, bounded retries, and clock injection (`SchedulerClock`).
- `grammers-mtsender` (`proxy` feature & `ConnectionParams`): typed `ProxyConfig` (including `http_only`), `ping_proxy`, `ProxyPool` round-robin failover with callback hook, and `ConnectionParams::ipv6_fallback`.
- `grammers-crypto` / `grammers-client` (opt-in `cdn` Cargo feature): MTProto S6 AES-256-CTR offset decryption and mandatory constant-time SHA-256 block verification for `upload.File::CdnRedirect` (`help.getCdnConfig`, `upload.getCdnFile`, `upload.reuploadCdnFile`, `upload.getCdnFileHashes`).
- `grammers-client` (opt-in `transfers` Cargo feature): byte-range and offset-resumable `DownloadIter`, `.part` resumable `Client::download_resumable`, upload progress/cancellation/size guardrails (`UploadOptions`), and `FILE_REFERENCE_EXPIRED` refresh hook.
- `grammers-client` (opt-in `desktop-updates` Cargo feature) & `grammers-session`: typed `DesktopUpdate` decoder covering 16 desktop state-sync update families, plus out-of-order and multi-hour offline-gap `MessageBox` replay tests.
- `grammers-client` (opt-in `entities` Cargo feature, implied by `markdown` and `html`): typed `EntityKind`/`TypedEntity` covering all 26 Layer 237 `MessageEntity` variants, safe UTF-16/UTF-8 conversion, and zero-dependency `parse_telegram_markdown`; extended `markdown` (`~~strike~~`, `||spoiler||`, `> blockquote`) and `html` (`<tg-spoiler>`, `<tg-emoji>`, `<ins>`, `<strike>`).
- `grammers-client` (opt-in `auth-extended` Cargo feature): QR login (`export_login_token`, `import_login_token`, `export_login_token_auto_migrate`, `accept_login_token`), email verification (`send_verify_email_code`, `verify_email_code`), `resend_login_code`, and `nearest_dc`.
- `grammers-client` (opt-in `reactions`, `stickers`, `inline-bots` Cargo features + album `silent`/unread mentions): reaction discovery, single-emoji `toggle_reaction`, who-reacted pagination, sticker sets/recent stickers/saved GIFs/`send_sticker`, all-12 `InlineResultKind` classification, `InlineResult::send_with_options`, `InputMedia::silent`, `get_unread_mentions`, and `read_mentions`.
- `grammers-client` (opt-in `account-settings` Cargo feature): privacy rules & global privacy config, notification settings, multi-step `report_messages`, active sessions & connected websites management, and 2FA cloud password queries/updates.
- `grammers-client` (opt-in `folders`, `topics`, `contacts`, `scheduling` Cargo features + `Client::leave_chat`): chat folders & shareable chatlists, Saved Messages sub-dialogs, forum topics CRUD & pagination, contacts management, scheduled message management, and safe group/channel `leave_chat`.
- `grammers-client` (opt-in `polls`, `bots-extended`, `peer-admin` Cargo features): polls/quizzes/votes & Layer 238 to-do lists, `/start` deep links/bot commands/callback answers, and group/channel creation, administration, invite links, join requests, and admin log.
- `grammers-client` (opt-in `translate`, `transcribe`, `passkeys`, `calls`, `stories` Cargo features): message/text translation with tone & peer toggle, voice/video-note audio transcription & rating, WebAuthn passkey login/registration/management, 1:1 & group/conference call signaling (`phone.*`, including `tde2e` join/chain-block hooks), and Telegram Stories reading, reacting, publishing, editing, stealth mode, viewer lists, and albums.

### Changed

- Adopted full `rust-template` repository layout, GitHub Actions workflows, `docs/ARCHITECTURE.md`, and directory-module `<module>/{mod.rs,tests.rs}` layout across all 8 workspace crates (zero inline `#[cfg(test)]` blocks).
- Centralized all dependencies in root `[workspace.dependencies]` using minimal semver (`"1"`, `"0.x"`), upgraded `jiff` to `1`, and switched `grammers-client` examples from compile-time `env!` to runtime `std::env::var`.
- Replaced `num-bigint`, `num-traits`, and `glass_pumpkin` with `crypto-bigint`, `crypto-primes`, and `zeroize` across `grammers-crypto` and `grammers-mtproto`.
- Replaced `libsql` in `grammers-session` with `rusqlite` (default) and optional `turso`.
- Replaced `hickory-resolver` in `grammers-mtsender` with `tokio::net::lookup_host`.
- Made `os_info`, `locate-locale`, and `mime_guess` optional Cargo features.
- `grammers-tl-types`: upgraded Telegram MTProto API schema (`api.tl`) to Layer 238 (`updateChannelTooLong#97926e24`, `walletStakingInfo#d90a0d4a`).
- Enforced workspace-wide `unsafe_code = "forbid"`.

### Fixed

- Replaced `File::CdnRedirect` panics in `grammers-client/src/client/files.rs` with `Err(InvocationError::Io(ErrorKind::Unsupported))`.
- Replaced network-reachable panics in `grammers-mtproto` (`Obfuscated::unpack`, `handle_future_salt`, `handle_msg_copy`, and mismatched `session_id`) with typed transport/deserialization errors.
- Redacted `DcOption::auth_key` and `ServerAddr::Proxied` in `fmt::Debug`.
- Fixed `ChannelKind::Community` decoding in SQL session storages.
- Fixed parser panics in `grammers-client` Markdown/HTML helpers on invalid `tg://user?id=` links, `user_id == 0` / `i64::MIN`, unmatched closing tags, and mid-surrogate/negative UTF-16 entity offsets.

### Removed

- Removed legacy Forgejo CI, `pre-commit`, `Makefile`, `includes/` (`check_deps_documented.rs`), `DEPS.md`, `crates/grammers` hello-world placeholder binary, `libsql`, `num-bigint`, `glass_pumpkin`, `hickory-resolver`, `serde_derive`, and `bencher`.

### Security

- Resolved GitHub CodeQL code-scanning alerts: explicit `permissions: contents: read` on all workflows, removed 2FA password hint logging from client examples, and replaced zero-initialized key/IV buffers in `grammers-crypto::calc_key` with `std::array::from_fn`.
