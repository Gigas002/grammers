# Decisions

- **2026-12-25 — Independent fork starting from Lonami `master` (`b2840bd`, Layer 237)**:
  - Maintained independently under `crates/` with `rust-template` gates (`scripts/gates.sh`, `crates/README.md`, `deny.toml`, `forbid(unsafe_code)`).
  - Reviewed `xD-Mohamed/grammers` for ideas: static/compact TL framing, encryption-only obfuscated CTR schedule optimization, HTTP & MTProto proxy support, and loopback sender testing.
- **2026-12-25 — Constant-time `crypto-bigint` + `zeroize` over `num-bigint` / `glass_pumpkin`**:
  - Replaces heap-allocated variable-time `num-bigint` and `glass_pumpkin` in RSA, DH, 2FA SRP, and prime checks with `crypto-bigint` + `zeroize`, comparing against original test vectors and negative MTProto security checks.
- **2026-12-25 — `rusqlite` default storage (system `libsqlite3`) + optional `turso`**:
  - Replaces `libsql` in `grammers-session` with `rusqlite` (default `sqlite-storage`, linked to system `libsqlite3`) and optional `turso-storage` (`turso`, `default-features = false`), sharing one storage test suite.
- **2026-12-25 — Optional client/sender/TL metadata crates & CDN error handling**:
  - Makes `os_info`, `locate-locale`, `mime_guess`, and `grammers-tl-types` heavy defaults optional; returns typed `InvocationError` / `io::Error` instead of panicking on `File::CdnRedirect`; adds HTTP CONNECT and MTProto (`dd`/`ee`) proxy support in `grammers-mtsender`.
- **2026-12-28 — Opt-in ChaCha20-Poly1305 AEAD in `grammers-crypto` (`aead`) and `grammers-session` (`encrypted-storage`)**:
  - Adds `chacha20poly1305 0.11` (RustCrypto, MIT/Apache-2.0, `#![forbid(unsafe_code)]`) behind an opt-in `aead` feature in `grammers-crypto` and wires it into `grammers-session` behind `encrypted-storage` so both `SqliteSession` (`rusqlite`) and `TursoSession` (`turso`) share pure-Rust application-level encryption without C SQLCipher dependencies, and downstream clients (`tgrs`) can reuse `grammers_crypto::aead` with custom domain-separated `EnvelopeFormat` headers.
- **2026-12-29 — Opt-in M2 transport, scheduler, CDN, transfer, and desktop-update features (`scheduler`, `cdn`, `transfers`, `desktop-updates`)**:
  - Every new capability added for TDLib parity is kept opt-in behind dedicated Cargo features (off by default) with zero new third-party dependencies, avoiding TDLib's monolithic coupling while keeping default builds minimal and backward compatible.
- **2026-12-29 — Opt-in M3 client wrapper features (`entities`, `auth-extended`, `reactions`, `stickers`, `inline-bots`, `account-settings`, `folders`, `topics`, `contacts`, `scheduling`, `polls`, `bots-extended`, `peer-admin`)**:
  - Every new high-level client wrapper module is gated behind a granular off-by-default Cargo feature with zero new third-party dependencies (including pure-Rust base64url for QR login URLs and zero-dependency Telegram-flavor Markdown parsing under `entities`), while existing `markdown` and `html` parsers imply `entities` and are hardened against panics on malformed input.
