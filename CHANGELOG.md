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
- Downloads from Telegram's CDN with its own RSA keys and authorization keys (`cdn` feature): `SenderPoolHandle::{invoke_in_cdn, set_cdn_keys}` in `grammers-mtsender`, `authentication::step2_cdn` in `grammers-mtproto`, and RSA keys in PEM format with their fingerprint in `grammers-crypto`.
- `grammers-crypto::aead`: `SecretKey::stretch` derives a key from a passphrase with Argon2id, and `EnvelopeFormat::GRAMMERS_V2` marks what is encrypted with one.
- `docs/PARITY.md`, with what TDLib has that is missing here, and `docs/PLAN.md`.
- `ReplyTo`, to reply to quotes, messages of other chats, stories, tasks and poll options, and `message::find_quote`, which finds a quote in a text that was edited.
- `SendOptions` for messages, albums (`Client::send_album_with_options`), inline results and forwarded messages: topics, sending as a channel, effects, protected content, scheduling and others.
- `Client::forward_messages_with_options`, `Client::delete_messages_for_me`, and `Client::pin_message_with_options`.
- Sounds of notifications (`account-settings` feature): `NotificationSound`, and `Client::{saved_sounds, upload_sound, save_sound, remove_saved_sound}`.
- `Client::download_media_with_cdn` (`cdn` and `fs` features).
- `SenderPoolHandle::invoke_for_files`, which uses connections that are only for files, and `ClientConfiguration::{download_connections, upload_connections}`.
- MTProto proxies that imitate TLS, whose secrets start with `ee` (`proxy` feature). `ping_proxy` also checks their secret.
- `ProxyPool::replace` and `SenderPoolHandle::reconnect`, to change the proxies or the network while connected.
- `ConnectionParams::connect_timeout` (30 seconds by default), which also covers the handshake.
- `grammers-crypto`: `two_factor_auth::generate_a`, for the secret exponent of `calculate_2fa`.
- `DialogFolder::{title_entities, title_noanimate, has_my_invites}` and `GlobalPrivacyConfig::disallowed_gifts`, so that editing one of them does not reset these.
- Profiles (new `profile` feature): `Client::{full_user, full_chat, set_name, set_bio, set_username}`, `FullUser` and `FullChat`.
- Drafts (new `drafts` feature): `Client::{save_draft, delete_draft, drafts, clear_all_drafts}`, `message::Draft` and `Dialog::draft`.
- Links to messages (new `message-links` feature): `Client::{message_link, message_embed_code}` and `LinkOptions`.
- Sponsored messages (new `sponsored` feature) in chats, videos and the feed, to view, click, report or hide them.
- `FileCache` (new `file-cache` feature), a directory where downloaded files are kept, with their size by kind and chat, and limits of size, age and number.
- `Client::{block, unblock, iter_blocked, block_from_replies}` (`contacts` feature).
- `Client::{add_to_chat_list, set_pinned, set_pinned_chats, set_marked_as_unread}` (`folders` feature).
- `Client::iter_thread`, for the messages of a topic, a thread or the comments of a post (`topics` feature).
- `Client::reactions_for`, with the reactions that you can add to a message and why there are none, and `Client::reaction_lists` (`reactions` feature, which enables `profile`).
- `Client::{sign_up, new_terms_of_service, accept_terms_of_service}` (`auth-extended` feature).
- `Client::{set_online, sensitive_content, show_sensitive_content, is_notified_of_new_contacts, notify_of_new_contacts}` (`account-settings` feature).
- `Client::{delete_history, clear_history}`, also for everyone, and `Client::{mark_as_read_until, mark_thread_as_read, mark_contents_as_read, view_messages, message_views}`.

### Changed

- Adopted full `rust-template` repository layout, GitHub Actions workflows, `docs/ARCHITECTURE.md`, and directory-module `<module>/{mod.rs,tests.rs}` layout across all 8 workspace crates (zero inline `#[cfg(test)]` blocks).
- Centralized all dependencies in root `[workspace.dependencies]` using minimal semver (`"1"`, `"0.x"`), upgraded `jiff` to `1`, and switched `grammers-client` examples from compile-time `env!` to runtime `std::env::var`.
- Replaced `num-bigint`, `num-traits`, and `glass_pumpkin` with `crypto-bigint`, `crypto-primes`, and `zeroize` across `grammers-crypto` and `grammers-mtproto`.
- Replaced `libsql` in `grammers-session` with `rusqlite` (default) and optional `turso`.
- Replaced `hickory-resolver` in `grammers-mtsender` with `tokio::net::lookup_host`.
- Made `os_info`, `locate-locale`, and `mime_guess` optional Cargo features.
- `grammers-tl-types`: upgraded Telegram MTProto API schema (`api.tl`) to Layer 238 (`updateChannelTooLong#97926e24`, `walletStakingInfo#d90a0d4a`).
- Enforced workspace-wide `unsafe_code = "forbid"`.
- **Breaking**: `grammers_crypto::factorize` and `two_factor_auth::calculate_2fa` return an `Option`: `None` if the server's numbers aren't valid.
- **Breaking**: new error variants: `authentication::Error::InvalidPq`, `DeserializeError::BadPadding`, and `UnsupportedVersion` in the errors of the SQLite and Turso sessions, for databases of newer versions.
- **Breaking**: `Message::refetch` takes `&mut self`.
- **Breaking**: `GlobalPrivacyConfig` is no longer `Eq`, and it and `DialogFolder` have new public fields.
- **Breaking**: participants can also be channels: `Participant::user` is now a method that returns an `Option`, and `Participant::peer` has the user or the channel.
- **Breaking**: encrypted sessions derive their key with Argon2id instead of a single SHA-256. All sessions are converted when they're opened, and previous versions can't open them afterwards. Opening an encrypted one takes about 90 ms instead of 3 ms, and about 2 seconds if `argon2` is built without optimizations.
- **Breaking**: new error variant `AeadError::InvalidParams`.
- **Breaking**: `ClientConfiguration` has new public fields, and `NotifySettings` too, which is no longer `Copy`.
- **Breaking**: `EmailVerifyPurpose::LoginSetup` has the `LoginToken`, and `VerifiedLogin` the one to continue with.
- Files are transferred through 2 connections to download and 4 to upload, so other requests no longer wait for them.
- Transport errors are always `InvocationError::Transport`, and the value of an RPC error is only taken from a whole number in its name (`FLOOD_WAIT_31`, but not `2FA_CONFIRM_WAIT_300`'s 2).
- Uploading an empty file, or a stream shorter than its size, is an error, as is downloading a file that ends up incomplete.
- The ID of photos and documents that have expired is 0, and documents have no name.
- Parts of files are no longer compressed before uploading them, which took 12 ms for each 512 KiB.
- Peers are cached in one transaction per response instead of one per peer, and password sign-ins no longer spend 42 ms proving that Telegram's prime is safe.
- **Breaking**: `SignInError::SignUpRequired` has the terms of service.

### Fixed

- Replaced `File::CdnRedirect` panics in `grammers-client/src/client/files.rs` with `Err(InvocationError::Io(ErrorKind::Unsupported))`.
- Replaced network-reachable panics in `grammers-mtproto` (`Obfuscated::unpack`, `handle_future_salt`, `handle_msg_copy`, and mismatched `session_id`) with typed transport/deserialization errors.
- Redacted `DcOption::auth_key` and `ServerAddr::Proxied` in `fmt::Debug`.
- Fixed `ChannelKind::Community` decoding in SQL session storages.
- Fixed parser panics in `grammers-client` Markdown/HTML helpers on invalid `tg://user?id=` links, `user_id == 0` / `i64::MIN`, unmatched closing tags, and mid-surrogate/negative UTF-16 entity offsets.
- A new authorization key is generated when Telegram no longer knows the one in the session. Every request failed before.
- A datacenter that does not answer no longer blocks the requests to the others, and connections that stopped working are noticed in two minutes at most.
- Requests waiting in a connection that fails get its error, so they are retried.
- Answers of 1 MiB, invalid requests given to `raw_invoke_in_dc`, very short answers, and datacenters with addresses that aren't an IP no longer stop the sender pool.
- Abridged connections (MTProto proxies with 16-byte secrets) no longer close with half of the authorization keys, and Intermediate ones no longer panic when a packet arrives in several pieces.
- The new address of a datacenter is kept after connecting to it.
- Updates are no longer lost: in the last difference of a channel, in the difference of an account (`qts` updates of bots), after `updateChannelTooLong`, when iterating dialogs, when `UpdateStream::next` is cancelled before the first state is known, or when the home connection closes while the updates channel is full.
- Poll votes, business connections and other rare updates no longer cause gaps, and a gap in the first updates of a bot no longer panics.
- `RequestScheduler` no longer loses a slot when a request that is waiting is cancelled.
- Proxy usernames and passwords with special characters work in `ProxyPool`.
- Sessions know which user is logged in after changing accounts, and `Session::peer_ref` returns its real ID. Messages can be sent to and found in the chat with yourself.
- SQLite and Turso sessions keep the access hash of peers that are repeated in a response, and can be opened after an interrupted migration.
- Files from the CDN no longer fail their verification when the end of their initialization vector isn't zero. They can have any size, and are downloaded from the main datacenter when the CDN can't be used.
- `DownloadIter` continues after an error or a cancellation instead of ending as if the file was complete, and downloads no longer repeat a request forever after signing out.
- Resumed downloads, byte ranges, and unusual chunk sizes no longer cross blocks of 1 MiB, which Telegram rejects.
- Uploads from a stream longer than the size send exactly that size.
- Global searches no longer end after the first page or start again, and searches in a chat no longer skip messages of the same second.
- `Message::refetch` works instead of always panicking.
- Polls with a solution, edits of only the caption of a story, and joining calls with a public key are valid requests.
- Forwarded messages and albums are returned in their place, and albums keep spoilers, video covers and timestamps.
- Changing a folder or the privacy settings no longer removes what wasn't changed.
- `User::bot_supports_chats` returned the opposite.
- Accounts that get their login codes by email can sign in.
- The Markdown generated for a message escapes what looks like formatting, so parsing it gives the same message, and escaped spoilers (`\||`) aren't parsed as such.
- Markdown messages keep their line breaks, list markers and text that looks like HTML.
- Rich messages are sent when editing, results of inline queries end, bans of many years don't end in the past, and the SVG outlines of stickers are valid.
- Many panics are now errors, or skip what isn't known: dialogs without information, expired media, sign-ins that need a payment, messages that no longer exist, and unexpected responses.
- `grammers-tl-parser` no longer panics on comments with non-ASCII characters.
- Long histories are deleted, unpinned or marked as read completely, instead of only their first part.
- Sent messages keep their effect, and the quote, task or poll option that they reply to.

### Removed

- Removed legacy Forgejo CI, `pre-commit`, `Makefile`, `includes/` (`check_deps_documented.rs`), `DEPS.md`, `crates/grammers` hello-world placeholder binary, `libsql`, `num-bigint`, `glass_pumpkin`, `hickory-resolver`, `serde_derive`, and `bencher`.

### Security

- Resolved GitHub CodeQL code-scanning alerts: explicit `permissions: contents: read` on all workflows, removed 2FA password hint logging from client examples, and replaced zero-initialized key/IV buffers in `grammers-crypto::calc_key` with `std::array::from_fn`.
- The HTML generated from messages is escaped. Before, anyone could add tags to it.
- Repeated, badly padded or misnumbered messages are not processed, as the MTProto security guidelines require.
- Handshake answers that nothing authenticates can no longer crash or hang the client.
- The password check (SRP) rejects unsafe values and uses a secret generated by the client, not by the server.
- `TursoSession` no longer leaves authorization keys and access hashes in the file after encrypting it or changing its key.
- The authorization key is not shown in the `Debug` of `authentication::Finished`.
- Limits for nested containers, packed data and nested Markdown, which could overflow the stack or use a lot of memory.
