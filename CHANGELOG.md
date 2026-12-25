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

### Changed

- Replaced `num-bigint`, `num-traits`, and `glass_pumpkin` with `crypto-bigint`, `crypto-primes`, and `zeroize` across `grammers-crypto` and `grammers-mtproto`.
- Replaced `libsql` in `grammers-session` with `rusqlite` (default) and optional `turso`.
- Replaced `hickory-resolver` in `grammers-mtsender` with `tokio::net::lookup_host`.
- Made `os_info`, `locate-locale`, and `mime_guess` optional Cargo features.
- Enforced workspace-wide `unsafe_code = "forbid"`.

### Fixed

- Replaced `File::CdnRedirect` panics in `grammers-client/src/client/files.rs` with `Err(InvocationError::Io(ErrorKind::Unsupported))`.
- Replaced network-reachable panics in `grammers-mtproto` (`Obfuscated::unpack`, `handle_future_salt`, `handle_msg_copy`, and mismatched `session_id`) with typed transport/deserialization errors.
- Redacted `DcOption::auth_key` and `ServerAddr::Proxied` in `fmt::Debug`.
- Fixed `ChannelKind::Community` decoding in SQL session storages.

### Removed

- Removed legacy Forgejo CI, `pre-commit`, `Makefile`, `includes/` (`check_deps_documented.rs`), `DEPS.md`, `crates/grammers` hello-world placeholder binary, `libsql`, `num-bigint`, `glass_pumpkin`, and `hickory-resolver`.
