# Architecture

This repository is an independent fork of [Lonami's `grammers`](https://codeberg.org/Lonami/grammers),
maintained for `tgrs` under the MIT / Apache-2.0 dual license. Upstream license and
copyright notices are preserved verbatim.

## Layout & Layering

All workspace crates live under `crates/` and obey the strict downward dependency graph in
[`crates/README.md`](../crates/README.md) (checked by `scripts/gates.sh crates`):

- **Schema & TL**: `grammers-tl-parser` → `grammers-tl-gen` → `grammers-tl-types`
- **Crypto**: `grammers-crypto` (constant-time `crypto-bigint` + `zeroize`, AES-IGE, obfuscated CTR, DH/RSA/2FA SRP)
- **Protocol (sans-I/O)**: `grammers-mtproto` (MTProto 2.0 framing, transports, auth handshake state machine)
- **Session storage**: `grammers-session` (`MemorySession`, `SqliteSession` on `rusqlite` default, optional `TursoSession`)
- **Network I/O**: `grammers-mtsender` (Tokio TCP, SOCKS5, HTTP CONNECT, MTProto obfuscated proxy)
- **High-level client**: `grammers-client`

## Safety & Quality Rules

- Workspace-wide `unsafe_code = "forbid"`.
- No panics on network/server responses (including CDN redirects).
- Live Telegram DC integration tests are marked `#[ignore]` so `scripts/gates.sh` and `scripts/stress.sh` run deterministically offline.
- Protocol and layer upkeep (Telegram API layers, security fixes) are owned directly by this repository.
