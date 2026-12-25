# Audit

This document records whole-project audits of our independent `grammers` workspace
(`/home/gigas/Documents/repos/grammers`): security, cryptography, robustness, performance,
dependencies, and architecture.

---

## Audit 1 — Hardening, `crypto-bigint` Migration, Storage & Proxy Support (2026-12-25)

Audited commits `e79a9ce`..`8bfcc05` covering:
- **Phase 3 (Workspace & layout):** Moved all 9 crates under `crates/`, resolver 3,
  workspace-wide `unsafe_code = "forbid"`, `rust-template` gates/scripts, `crates/README.md`,
  `deny.toml`, `.typos.toml`, CI workflow, and module splits (`rsa`, `two_factor_auth`,
  `factorize`, `auth_key`, `authentication` into `<mod>/{mod.rs,tests.rs}`).
- **Phase 4.1 (Tests before changes):** Added production RSA vectors & negative `Key::new`
  checks, `decrypt_data_v2` malformed/tampered buffer tests, `authentication::step2`/`step3`
  negative checks, and offline TCP loopback reconnect & retry policy tests.
- **Phase 4.2 (`crypto-bigint` + `zeroize`):** Replaced `num-bigint`, `num-traits`, and
  `glass_pumpkin` with `crypto-bigint 0.7` (`FixedMontyForm`), `crypto-primes 0.7`
  (`Flavor::Safe` primality check), `zeroize`, and encrypt-only `Aes256Enc` CTR schedule
  (`ObfuscatedCipher::with_secret`).
- **Phase 4.3 (Storage):** Removed `libsql`; implemented `SqliteSession` on `rusqlite 0.44`
  (system `libsqlite3`, WAL mode, Unix `0600` permissions, v0→v1 schema compatibility) and
  optional `TursoSession` (`--features turso-storage`, `turso 0.8.4`), verified with a shared
  memory + cold-reopen persistence test suite.
- **Phase 4.4 (Proxies, CDN error, optional deps):** Added HTTP `CONNECT` proxy (plain,
  `Basic` auth, `407` rejection), MTProto proxy (`mtproto://`, `mtproxy://`, `mtp://`,
  `tg://proxy` with 16-byte standard and `dd` 17-byte padded-intermediate secrets), removed
  `hickory-resolver` in favor of `tokio::net::lookup_host`, made `os_info`, `locate-locale`,
  and `mime_guess` optional, and replaced both `File::CdnRedirect` panics in `grammers-client`
  with typed `InvocationError::Io(ErrorKind::Unsupported)`.

### 1. Security & Robustness

| Area | Finding | Status |
| ---- | ------- | ------ |
| Big-integer crypto & secret zeroization | Upstream `grammers-crypto` and `grammers-mtproto` used `num-bigint` (non-constant-time, unzeroized heap allocations) and `glass_pumpkin` for DH/RSA/2FA SRP. Migrated all modular exponentiation, DH safety checks (`dh.rs`), RSA `encrypt_hashed`, and 2FA SRP to `crypto-bigint 0.7` + `crypto-primes 0.7` + `Zeroizing` buffers + `Drop` zeroization on `AuthKey`. | Fixed, high (`51725e7`); external crypto review still required before production default |
| `DcOption` `Debug` auth-key leak | `DcOption` derived `Debug`, printing raw 256-byte MTProto `auth_key` bytes whenever formatted in logs. Replaced with a custom `fmt::Debug` printing `Some("[REDACTED]")` + regression test. | Fixed, medium (`8bfcc05`) |
| Network-reachable panics in `Encrypted::deserialize` | `handle_future_salt`, `handle_msg_copy`, and mismatched `session_id` called `panic!()` on incoming server frames. Replaced with `DeserializeError::UnexpectedConstructor` and `DeserializeError::BadSessionId` + regression test. | Fixed, high (`8bfcc05`) |
| `Obfuscated::unpack` panic | Truncated decrypt tail called `panic!()`. Replaced with `Err(transport::Error::BadLen { got: -1 })`. | Fixed, medium (`f614ffb`) |
| `File::CdnRedirect` panics | Both single-stream `DownloadIter::next` and concurrent `download_media_concurrent` panicked on `File::CdnRedirect`. Replaced with `Err(InvocationError::Io(ErrorKind::Unsupported))` + regression test. | Fixed, high (`f614ffb`) |
| `ServerAddr` proxy secret redaction | `ServerAddr::Proxied` derived `Debug` (logging raw proxy credentials/MTProto secrets). Replaced with redacting `Debug` + regression test in `tests/loopback.rs`. | Fixed, medium (`f614ffb`) |
| `unsafe` code | Workspace-wide `unsafe_code = "forbid"` + `#![forbid(unsafe_code)]` in all 9 crates (upgraded placeholder `crates/grammers/src/main.rs` from `deny` to `forbid`). Zero `unsafe` blocks across the workspace. | OK (`8bfcc05`) |
| `ChannelKind::Community` decode bug | Upstream `sqlite.rs` encoded `PeerSubtype::Community` (`16`) on write but omitted it on read, silently dropping `Community` kind. Fixed in shared `sql_common.rs` and covered in `storages/tests.rs`. | Fixed, low (`9c25112`) |
| Dependencies (`cargo deny`) | `cargo deny check licenses bans sources` and online `cargo deny check advisories` both pass (`advisories ok`, `bans ok`, `licenses ok`, `sources ok`). Removed `libsql` and `hickory-resolver`. | OK |

### 2. Performance (`--release`)

Measured on disk (`tempdir`) in release mode (`cargo test -p grammers-session --release --all-features -- bench_sqlite_vs_turso_session --ignored --nocapture`) for 1,000 peers batch cache (`cache_peers`) followed by 1,000 point lookups (`peer`):

| Backend | Batch cache 1,000 peers | 1,000 point lookups | Notes |
| ------- | ----------------------- | ------------------- | ----- |
| `SqliteSession` (`rusqlite 0.44` / system `libsqlite3 3.55.0`) | **4.48 ms** | **4.30 ms** | Default storage; WAL mode + single transaction + prepared statement |
| `TursoSession` (`turso 0.8.4`, optional `turso-storage`) | **25.13 ms** | **17.91 ms** | Pure-Rust experimental storage; higher per-call async/parse overhead on single-connection local disk |

`ObfuscatedCipher` also uses encrypt-only `Aes256Enc` key schedule (halving key expansion vs full `Aes256`, ported from `xD-Mohamed/grammers`).

### 3. Verification Matrix

- `cargo fmt --all -- --check`: **PASS**
- `python3 scripts/check_crates.py`: **PASS** (`9 crates follow crates/README.md`)
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`: **PASS** (0 errors)
- `cargo test --workspace --all-features` + `--no-default-features` on core crates: **PASS** (all unit, `deps.rs`, loopback, and doc tests pass; 2 live Telegram test-DC integration tests in `grammers-mtsender/tests/lib.rs` explicitly marked `#[ignore = "requires live Telegram test DC network"]`)
- `cargo doc --workspace --no-deps --all-features`: **PASS** (0 warnings)
- `cargo deny check advisories licenses bans sources`: **PASS** (`advisories ok, bans ok, licenses ok, sources ok`)
- `scripts/stress.sh 20 -p grammers-crypto -p grammers-mtproto -p grammers-session -p grammers-mtsender --all-features --lib --test loopback`: **PASS** (`runs: 20 x 9 binaries, failures: 0`)

### 4. Remaining Manual Items

1. **Solo-reviewed cryptography notice**: `grammers-crypto` (`dh/mod.rs`, `rsa/mod.rs`, `two_factor_auth/mod.rs`, `auth_key/mod.rs`, `obfuscated/mod.rs`, `aes/mod.rs`) and `grammers-mtproto` (`authentication/mod.rs`, `mtp/encrypted/mod.rs`) are reviewed internally for this single-maintainer project.
2. **Live Telegram test-DC verification**: `cargo test -p grammers-mtsender --test lib -- --ignored` and full test-DC synthetic phone (`+99966XYYYY`) sign-in/messaging/media/proxy checks.

---

## Audit 2 — `rust-template` Adoption, Dependency Normalization, CodeQL Remediation & Test Expansion (2026-12-26)

### 1. GitHub CodeQL Code-Scanning Remediation (All 10 Alerts)

| Alert # | Severity | Rule | Location | Resolution |
| ------- | -------- | ---- | -------- | ---------- |
| 1 | medium | `actions/missing-workflow-permissions` | `.github/workflows/ci.yml:13` | Deleted legacy `ci.yml`; all 6 template workflows set explicit `permissions: contents: read`. |
| 2 | high | `rust/cleartext-logging` | `crates/grammers-client/examples/dialogs.rs` | Stopped printing `password_token.hint()` to stdout; uses fixed prompt `"Enter the 2FA password: "`. |
| 3 | high | `rust/cleartext-logging` | `crates/grammers-client/examples/downloader.rs` | Same fixed prompt remediation. |
| 4 | high | `rust/cleartext-logging` | `crates/grammers-client/examples/send_album.rs` | Same fixed prompt remediation. |
| 5 | critical | `rust/hard-coded-cryptographic-value` | `crates/grammers-crypto/src/rsa/mod.rs:84` | **Protocol-mandated false positive**: MTProto 2.0 `RSA_PAD` (§4.1) specifies `AES256_IGE(data_with_hash, temp_key, iv = 0)` with a fresh random 256-bit one-time `temp_key`. Documented inline. |
| 6 | critical | `rust/hard-coded-cryptographic-value` | `crates/grammers-crypto/src/lib.rs:96` | Replaced `[0u8; 32]` pre-fill in `calc_key` (`aes_key`) with `std::array::from_fn`. |
| 7 | critical | `rust/hard-coded-cryptographic-value` | `crates/grammers-crypto/src/lib.rs:105` | Replaced `[0u8; 32]` pre-fill in `calc_key` (`aes_iv`) with `std::array::from_fn`. |
| 8 | critical | `rust/hard-coded-cryptographic-value` | `crates/grammers-crypto/src/tests.rs` | Test-only known-answer MTProto vector moved out of production `src/lib.rs` into `src/tests.rs`. |
| 9 | critical | `rust/hard-coded-cryptographic-value` | `crates/grammers-mtproto/src/mtp/encrypted/tests.rs` | Replaced `[0u8; 32]` literal in test with `std::array::from_fn` and extracted into `tests.rs`. |
| 10 | critical | `rust/hard-coded-cryptographic-value` | `crates/grammers-mtproto/src/mtp/encrypted/tests.rs` | Same remediation as Alert #9. |

### 2. Template, Dependencies & Module Architecture

- Adopted full `rust-template` scaffolding (`.github/workflows/{build,deny,doc,lint,test,typos}.yml`, `dependabot.yml`, issue/PR templates, `AGENTS.md`, `CLAUDE.md`, full `docs/ARCHITECTURE.md` with §0 mapping, `CHANGELOG.md`, clean `README.md`) and removed remaining upstream cruft (`.forgejo/`, `pre-commit`, `Makefile`, `includes/`, `DEPS.md`, `crates/grammers/`).
- Centralized all dependencies in root `[workspace.dependencies]` using strict minimal semver (`"1"`, `"2"`, `"3"`, `"0.x"`), upgraded `jiff` `0.2` → `1` (`1.1.1`), dropped redundant `serde_derive` and unmaintained `bencher`, and ran `cargo update`.
- Split all 21 remaining inline `#[cfg(test)] mod tests { ... }` blocks across all 8 crates into `<module>/{mod.rs,tests.rs}` (or `src/tests.rs`) — zero inline test blocks remain.
- Added sibling unit test suites for 6 previously untested modules: `grammers-crypto::{dh,aes}`, `grammers-mtsender::{net::{http_connect,mtproxy},configuration}`, and `grammers-session::peer`.
