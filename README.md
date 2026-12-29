# grammers

Pure-Rust Telegram MTProto 2.0 protocol stack and async client workspace, maintained
independently for [`tgrs`](https://github.com/Gigas002/tgrs) and other Rust Telegram
clients.

Forked from [Lonami's `grammers`](https://codeberg.org/Lonami/grammers) (MIT OR Apache-2.0)
and hardened with `crypto-bigint` + `zeroize`, system-SQLite (`rusqlite`) + optional
`turso` session storage, HTTP `CONNECT` & MTProto proxies, non-panicking frame/CDN
handling, and workspace-wide `#![forbid(unsafe_code)]`.

## Workspace crates

See [crates/README.md](crates/README.md) for the enforced dependency graph and ownership
rules.

| Crate | Purpose |
| ----- | ------- |
| `grammers-tl-parser` | Telegram `.tl` schema parser |
| `grammers-tl-gen` | Rust code generator for TL definitions |
| `grammers-tl-types` | Generated Telegram API (Layer 238) and MTProto types & functions |
| `grammers-crypto` | AES-IGE, obfuscated CTR (`Aes256Enc`), constant-time DH/RSA/2FA SRP (`crypto-bigint` + `crypto-primes` + `zeroize`) |
| `grammers-mtproto` | Sans-I/O MTProto 2.0 framing, transports (`Abridged`, `Intermediate`, `PaddedIntermediate`, `Full`, `Obfuscated`), handshake state machine |
| `grammers-session` | `Session` trait, `MemorySession`, `SqliteSession` (`rusqlite`, default), optional `TursoSession` (`turso-storage`), and `MessageBox` update state |
| `grammers-mtsender` | Async Tokio TCP / SOCKS5 / HTTP `CONNECT` / MTProto proxy (`mtproto://`, `mtproxy://`, `tg://proxy`) transport & `SenderPool` |
| `grammers-client` | High-level ergonomic async Telegram client API |

## Key feature flags

- `grammers-session`:
  - `sqlite-storage` *(default)* — SQLite session storage via `rusqlite` (system `libsqlite3`, WAL mode, Unix `0600` permissions)
  - `turso-storage` — experimental pure-Rust SQLite-compatible storage via `turso`
  - `encrypted-storage` — encrypts the keys and access hashes in the file of the session
  - `serde` — `Serialize`/`Deserialize` on session data types
- `grammers-mtsender`:
  - `os-info`, `locate-locale` *(default)* — optional host OS/locale detection (disable for minimal/Android builds)
  - `proxy` — SOCKS5, HTTP `CONNECT` (with Basic auth), and MTProto proxy (`mtproto://`, `mtproxy://`, `tg://proxy`),
    with any kind of secret, including the ones to imitate TLS
- `grammers-client`:
  - `fs`, `mime-guess` *(default)* — file helpers and MIME guessing
  - `proxy` — enables `grammers-mtsender/proxy`
  - `markdown`, `html`, `parse_invite_link` — optional parsers
  - the rest are listed in the documentation of the crate

What TDLib can do and grammers can't yet is in [docs/PARITY.md](docs/PARITY.md), and the order in
which it's planned in [docs/PLAN.md](docs/PLAN.md).

## Development & quality gates

```sh
scripts/gates.sh                 # fmt, typos, crates, deny, clippy x3, test x3, doc
scripts/gates.sh quick           # fmt, clippy, and test at the default feature level
scripts/stress.sh 20             # run every test binary 20x in parallel
```

Live Telegram Test-DC integration tests are marked `#[ignore]` so offline runs stay
deterministic:

```sh
cargo test -p grammers-mtsender --test lib -- --ignored
```

## License

Dual-licensed under either:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option. Original work copyright Lonami Exo and the `grammers` project contributors.
