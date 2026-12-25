# The crates

Every crate in this independent `grammers` repository, what it may depend on, and what it
owns. Checked by `scripts/check_crates.py` (`scripts/gates.sh crates`).

Each crate lives in `crates/<name>/`.

## The graph

Arrows point from a crate to what it may depend on. Dependencies point down only.

```mermaid
flowchart TD
    grammers[grammers]
    grammers_client[grammers-client]
    grammers_mtsender[grammers-mtsender]
    grammers_session[grammers-session]
    grammers_mtproto[grammers-mtproto]
    grammers_crypto[grammers-crypto]
    grammers_tl_types[grammers-tl-types]
    grammers_tl_gen[grammers-tl-gen]
    grammers_tl_parser[grammers-tl-parser]

    grammers --> grammers_client
    grammers_client --> grammers_crypto
    grammers_client --> grammers_mtsender
    grammers_client --> grammers_session
    grammers_client --> grammers_tl_types
    grammers_mtsender --> grammers_mtproto
    grammers_mtsender --> grammers_session
    grammers_mtsender --> grammers_tl_types
    grammers_session --> grammers_tl_types
    grammers_mtproto --> grammers_crypto
    grammers_mtproto --> grammers_tl_types
    grammers_tl_types --> grammers_tl_gen
    grammers_tl_types --> grammers_tl_parser
    grammers_tl_gen --> grammers_tl_parser
```

## The rules

<!-- crates:begin -->
| Crate | Depends on | Tests also use | Restricted dependencies |
| ----- | ---------- | -------------- | ----------------------- |
| `grammers-tl-parser` |  |  |  |
| `grammers-tl-gen` | `grammers-tl-parser` |  |  |
| `grammers-tl-types` | `grammers-tl-gen`, `grammers-tl-parser` |  |  |
| `grammers-crypto` |  |  |  |
| `grammers-mtproto` | `grammers-crypto`, `grammers-tl-types` |  |  |
| `grammers-session` | `grammers-tl-types` |  | `libsql`, `rusqlite`, `turso` |
| `grammers-mtsender` | `grammers-mtproto`, `grammers-session`, `grammers-tl-types` |  | `tokio-socks` |
| `grammers-client` | `grammers-crypto`, `grammers-mtsender`, `grammers-session`, `grammers-tl-types` |  |  |
| `grammers` | `grammers-client` |  |  |
<!-- crates:end -->

The restricted libraries:
<!-- restricted:begin -->
`libsql`, `rusqlite`, `tokio-socks`, `turso`
<!-- restricted:end -->

## Who owns what

| Crate | Owns | Never |
| ----- | ---- | ----- |
| `grammers-tl-parser` | Parsing Telegram `.tl` schema definitions | Code generation or I/O |
| `grammers-tl-gen` | Generating Rust types/functions from parsed TL schemas | Network or crypto |
| `grammers-tl-types` | Generated Telegram API & MTProto types + serialization | Async runtime or network |
| `grammers-crypto` | AES-IGE, obfuscated CTR, DH/RSA/2FA SRP math, auth-key helpers | Network I/O |
| `grammers-mtproto` | Sans-I/O MTProto 2.0 framing, transports, handshake state machine | Async sockets or disk I/O |
| `grammers-session` | Session storage (`MemorySession`, `SqliteSession` on `rusqlite`, optional `TursoSession`) and `MessageBox` update state | Network sockets |
| `grammers-mtsender` | Async Tokio TCP / SOCKS5 / HTTP / MTProto proxy transport & sender pool | High-level UI/domain models |
| `grammers-client` | High-level ergonomic Telegram client API | Secret chats or UI |
| `grammers` | Placeholder binary crate from upstream | Library exports |
