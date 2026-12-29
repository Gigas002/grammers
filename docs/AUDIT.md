# Audit

A whole-workspace audit of grammers (2026-12-29, from `bd53ce2`) in six parts: bugs (§2),
performance with a comparison against TDLib (§3), security and robustness (§4), usability
(§5), code quality, tests and project hygiene (§6), and architecture and layers (§7,
against [ARCHITECTURE.md](ARCHITECTURE.md) and [crates/README.md](../crates/README.md)).
§8 lists what was left open, and §9 is the checklist to re-run the audit. The two audits of
2026-12-25 and 2026-12-26 are in this file's history, at `bd53ce2`.

Each finding says what was found, how serious it is, and what was done: **fixed** (with
the commit), **accepted** (with the reason), or **OK** (checked, nothing to do). Every fix
is its own commit, with a regression test that fails without it where one can be written.

Severity: **high** (a crash in normal use, data loss, a broken state, a security hole
reachable by normal input), **medium** (wrong behavior in a reachable case, an ignored
setting, a large waste of time or memory), **low** (hardening, polish, or needs an unusual
setup).

## 1. Method

Every source file of the 8 crates was read, along with the examples, manifests, scripts,
workflows and docs. The generated code of `grammers-tl-types` was checked through its
generator and by comparing every flag shared by several fields in `api.tl` with its uses.

Suspicions were reproduced with unit tests, and with programs that connect the real sender
pool and client to a server on the same machine, which completes the handshake and then
misbehaves in one way: it doesn't answer, closes the connection, rejects the key, or answers
with too little data. The client crate now has such a server for its tests
(`src/test_server.rs`).

**Telegram was never contacted**, with grammers or with TDLib, and no account was used. What
its servers really answer in the cases below comes from its documentation and from TDLib's
source code.

Each fix was committed after its test failed without it and passed with it, the quick gate,
and `scripts/stress.sh 20`. The exceptions:

- The tests of 11 fixes use something that the fix adds, so without it they don't compile. The
  failure was seen with a separate program for `786533c`, `350ab6b`, `b016ab4`, `71eef48`, `611477d` and
  `b6405df`, and by raising the limit for `5d0a1f8`. For `d681dbc`, `2a635fd`, `af9af7c` and `2e33ab9` it was only
  read in the code.
- The short answers of `8e307e7` were also only seen to stop the pool with a program: its test
  passes with the fix, and wasn't run without it.
- The tests of `aff2f92` and `187862c` were seen to fail by hand, not with the script used for the rest.

## 2. Bugs

### Connections and protocol (`grammers-mtproto`, `grammers-mtsender`)

| Area | Finding | Status |
| ---- | ------- | ------ |
| Unknown authorization keys | Telegram's transport error 404 reached the pool as a deserialization error, so a new key was never generated: every request with that session failed forever. | Fixed, high (`c6a2805`) |
| A slow datacenter | The pool connected in the loop that hands out requests, without a time limit. One datacenter that didn't answer stopped the requests to all others. Connecting is now part of each connection, limited by the new `ConnectionParams::connect_timeout` (30 s). | Fixed, high (`b6405df`) |
| Large answers | Answers were asserted to be under the size limit of requests. A 1 MiB part, the largest that `upload.getFile` allows, panicked and stopped the pool. The library itself asks for 512 KiB at most. | Fixed, medium (`8ddabc2`) |
| Dead connections | Pings were sent, but nobody checked for the answers: after a network change, requests waited until the system gave up, about 15 minutes on Linux. It's now 2 minutes at most. | Fixed, medium (`d681dbc`) |
| Failed connections | Requests still in the channel of a connection that failed got a wrong error, which isn't retried (38 of 6000 in the reproduction). | Fixed, medium (`0309031`) |
| Bad requests and short answers | A body that isn't a request given to `raw_invoke_in_dc`, or an answer with less than 4 bytes, panicked and stopped the pool. | Fixed, medium (`8e307e7`) |
| Abridged transport | Encrypted data starting with a negative number was taken for an error, so with half of all keys short answers closed the connection. MTProto proxies with 16-byte secrets use it. | Fixed, medium (`2f9eb87`) |
| Intermediate transport | A packet split in its last 4 bytes was reported as complete, and the caller panicked. Not used by default. | Fixed, medium (`a4bdcb9`) |
| Datacenter addresses | The new address of the datacenter just connected to was replaced by the old one (`611477d`, medium). An address that isn't an IP stopped the pool (`71eef48`, low). | Fixed |
| Notice of a closed connection | It was dropped if the updates channel was full, so missed updates weren't asked for until 15 minutes later. | Fixed, medium (`e501521`) |
| Initial state of updates | Lost if `next()` was cancelled at that point, as `select!` does. | Fixed, medium (`aff2f92`) |
| Scheduler | A slot was lost if the request that got it was cancelled. After 8, everything waited forever. | Fixed, medium (`0efe48b`) |
| Values of RPC errors | The first digits of the name were the value: 2 for `2FA_CONFIRM_WAIT_300`. | Fixed, medium (`881692b`) |
| Proxy credentials | Not encoded in URLs, so passwords with `@`, `:`, `/`, `#` or `%` didn't work in `ProxyPool`. | Fixed, medium (`50fd35b`) |
| Messages sent to yourself | The message of the resulting update was from the user zero, which panicked in debug builds. | Fixed, medium (`0b3b2ea`) |
| Extreme values | The lowest status and extreme server times overflowed, which panics in debug builds. | Fixed, low (`b0d4f3e`, `9e7a641`) |
| Dropped updates | Nothing was logged in the first 5 minutes of a connection. | Fixed, low (`2a635fd`) |

### Updates and sessions (`grammers-session`)

| Area | Finding | Status |
| ---- | ------- | ------ |
| Updates after a gap | Those in the last difference of a channel (edits, deletions, pins), and those of the box without a gap in the one of an account (every `qts` update of bots), were ignored as already handled. | Fixed, high (`4526b79`) |
| `updateChannelTooLong` | Its `pts`, the newest, replaced the local one, so everything in between was lost. | Fixed, high (`7d7d8ab`) |
| Iterating dialogs | Replaced the state of every channel, so its updates since the last one processed were lost. | Fixed, high (`a56b3f5`) |
| `qts` before `pts` | A bot whose first updates had a gap in `qts` panicked. | Fixed, medium (`f413375`) |
| State of rarer updates | Poll votes, business connections, managed bots, guest queries, star subscriptions and widgets weren't tracked, so the next update looked like a gap. Deletions of several business messages were counted once per message. | Fixed, medium (`bcd85fd`) |
| Access hashes | SQLite and Turso lost the hash of a peer that appeared twice in a batch, the second time without it. | Fixed, medium (`122051d`) |
| The logged-in user | SQLite and Turso returned any user that had ever logged in, `MemorySession` none (`85064b8`), and `peer_ref` returned the special ID instead of the real one (`60cc114`). | Fixed, medium |
| Unknown ranges of IDs | Panicked in release builds when used. | Fixed, medium (`9255522`) |
| Interrupted migration | The database could never be opened again. | Fixed, medium (`f522955`) |
| Newer databases | Opened as if they had the current format. Now an error. | Fixed, low (`af9af7c`) |
| Unexpected updates | Assertions on data from the network, and an overflow of the clock. | Fixed, low (`29c205b`) |
| `next_raw` cancelled | If it's cancelled while peers are being stored, those updates are lost. Only happens in sessions that wait, which none of the included ones does. | Accepted, low: fixing it needs another buffer |

### Client (`grammers-client`)

| Area | Finding | Status |
| ---- | ------- | ------ |
| Downloads after an error | `DownloadIter` returned the end of the file after any error or cancellation, so a caller that retried got an incomplete file and no error. | Fixed, high (`cca65c9`) |
| Uploads of streams | The last part had whatever could be read instead of what remained of `size`: another file was uploaded, without an error. | Fixed, high (`273a506`) |
| Unauthorized downloads | Repeated without a pause for as long as the answer was the same, 4495 times per second in the reproduction. Signing out during a download is enough. | Fixed, high (`c1463f7`) |
| `Message::refetch` | Always panicked. It now takes `&mut self`. | Fixed, high (`e536091`) |
| Values that share a flag | Polls with a solution, story edits with only a caption, and joining calls with a key but no block were sent as invalid requests. Three round trips fail with the old values. | Fixed, high (`187862c`) |
| Blocks of 1 MiB | Requests crossed them when resuming, with byte ranges and with some chunk sizes, which Telegram rejects. | Fixed, medium (`436c38e`) |
| Incomplete files | Large downloads could leave zeros in the place of missing data; errors of the last write were ignored; the partial file of another download was continued. | Fixed, medium (`03c01c3`) |
| Searches | Global ones could end after the first page or start again; the ones in a peer skipped messages sent in the same second. | Fixed, medium (`d7f71ea`) |
| Forwarded messages | Returned in the wrong place if some failed. | Fixed, medium (`d1c80be`) |
| Chat with yourself | Its messages weren't found by ID, nor the pinned one. | Fixed, medium (`e5070dc`) |
| Participants and dialogs | Panicked if they had a channel, or if there was no information about the peer. | Fixed, medium (`f938498`, `9de6246`) |
| Signing in | Having to pay hit an `unimplemented!`. | Fixed, medium (`6fe6460`) |
| Missing messages | `load_message`, `forward_to` and `reply_album` without media panicked. | Fixed, medium (`ee98674`) |
| Expired media | Asking for its ID or name panicked. | Fixed, medium (`19de3ce`) |
| Albums | Lost spoilers, video covers and timestamps. | Fixed, medium (`82a1e35`) |
| Editing folders and privacy | Changing one thing removed what the types had no place for: the formatting and links of folders (`56d3ec4`), the gifts that aren't allowed (`2e33ab9`). | Fixed, medium |
| Outlines of stickers | Had control characters instead of numbers. | Fixed, medium (`ad5176f`) |
| `User::bot_supports_chats` | Was the opposite. | Fixed, medium (`45b9096`) |
| Markdown | `a\nb` was sent as `ab`; headings and items of lists were joined with what followed; `Vec<T>` was removed. | Fixed, medium (`b8f4cc7`) |
| Rich messages | Ignored when editing. | Fixed, medium (`a536398`) |
| Results of inline queries | Never ended if the next offset was empty. | Fixed, medium (`142a4f2`) |
| Long bans | Their end date overflowed, so they ended in the past. | Fixed, medium (`4d51c37`) |
| Unexpected responses | Panicked. Now errors. | Fixed, low (`28aa724`) |
| Comments in `.tl` files | The parser panicked if they had non-ASCII characters. Only when building. | Fixed, low (`56043b2`) |
| Short chunks | `iter_download` with a known size ends without an error if Telegram sends less than what was asked for. | Accepted, low: writing to a file does check it |

## 3. Performance

Base and final, on the machine described below, interleaved (`scripts/measure.py`):

| Area | Finding | Status |
| ---- | ------- | ------ |
| Uploads | Every part of a file was compressed at the best level, usually for nothing: 12 ms to make a part of 512 KiB 103 bytes larger. Packing and encrypting the parts of a 64 MiB file: **1.619 s → 147 ms** (median of 10). | Fixed, medium (`0ed920f`) |
| Caching peers | The client's session stored every peer in its own transaction. 5000 peers in 50 batches in a SQLite file: **163.8 → 23.7 ms** (median of 30). | Fixed, medium (`4c956e7`) |
| Password sign-ins | Telegram's prime was proven to be safe every time, found by the comparison below. New keys already compared it with a built-in one, and now passwords do too, as in TDLib: **41.6 ms → 0.4 µs** (best of 7 rounds of at least 100 ms, as the rest of the cryptography here). | Fixed, low (`27d3165`) |
| Downloads | 128 MiB from a server in the same process: 519.4 / 515.9 ms, 9.6 / 12.3 MB of peak RSS, base / final (median of 20). The time is the same; parts now wait in memory for the ones before them, up to a limit. | OK |
| Start | Opening a session until it's ready to log in: 3.97 / 4.01 ms with a new file, 1.85 / 1.75 ms with an existing one, base / final (median of 30). Unchanged. | OK |
| Parsing messages | A long message 2000 times (median of 20), base / final: HTML 251.7 / 252.1 ms, Markdown 129.7 / 131.8 ms, Telegram's Markdown 49.3 / 50.6 ms. Up to 3 % slower, for the fixes of §2 and §4. | OK |
| Factorizing | 0.76 ms for each new key, 4 times what TDLib takes. Its time is in 128-bit remainders: simplifying the squares only made it 8 % faster, and avoiding them needs more code for something that is done once per key. | Accepted, low |

The machine: AMD Ryzen 5 5600H, 14 GB of RAM, bcachefs on NVMe, Linux 7.4, Rust 1.101, release
builds.

### Compared to TDLib

TDLib 1.8.73 (Arch's `telegram-tdlib`), used from Rust with `tdlib-rs` 1.4.0 (`ad6bf35`), against
grammers at `27d3165`. **Offline only**: this says nothing about how long requests or transfers take
with Telegram, nor about large accounts. Both ran without a network (`unshare -rn`), because TDLib
connects as soon as it starts.

| Scenario | TDLib | grammers |
| -------- | ----- | -------- |
| Start with no database, until ready to log in (median of 30) | 19.87 ms, 35.5 MB | **4.50 ms, 6.5 MB** |
| Start with an existing one (median of 30) | 19.66 ms, 35.1 MB | **2.15 ms, 6.4 MB** |
| HTML, 60 UTF-16 units and 5 entities (best of 3 runs, as all the parsing) | 7.26 µs | **2.20 µs** |
| HTML, 3418 UTF-16 units and 291 entities | 298.4 µs | **121.6 µs** |
| Markdown, 60 UTF-16 units and 5 entities | 7.65 µs (`MarkdownV2`) | **1.52 µs** (CommonMark), **0.42 µs** (Telegram's) |
| Markdown, 3418 UTF-16 units and 291 entities | 319.9 µs (`MarkdownV2`) | **66.9 µs** (CommonMark), **24.3 µs** (Telegram's) |
| AES-256-IGE, 64 bytes | 209 ns | **87 ns** |
| AES-256-IGE, 8 KiB: encrypt / decrypt | **8.4 µs** / 11.2 µs | 8.7 µs / **8.6 µs** |
| Diffie-Hellman of a new key | **3.05 ms** | 9.1 ms |
| Factorizing the `pq` of a new key | **0.17 ms** | 0.76 ms |
| Size of the program of these scenarios | 7.6 MB, and 41.0 MB of `libtdjson.so` | **5.0 MB** |

What these numbers mean:

- **They don't do the same.** TDLib opens a database for messages, files and chats and has its own
  threads; grammers only stores keys, peers and the state of updates. Whoever needs those has to
  write them on top of grammers, with their cost.
- **The parsers gave the same text length and number of entities**, but the formats of Markdown
  differ, and TDLib's times include converting to and from JSON, which is how `tdlib-rs` uses it:
  27 µs for 5000 characters without any entity, and more with them.
- **The Diffie-Hellman exponentiation is 3 times slower** in constant-time Rust
  (`crypto-bigint`) than with OpenSSL, which has assembly for it. It's done once per key, so about 6 ms for each
  datacenter in the life of a session.
- The cryptography of TDLib was measured with its own benchmarks (`bench_crypto` and
  `bench_handshake`, built from the same version with OpenSSL 4.1.1), and that of grammers with a
  program that does the same operations on the same sizes.

Not measured: requests and transfers with Telegram, and updates and memory of a real account, since
nothing here contacts Telegram.

## 4. Security and robustness

| Area | Finding | Status |
| ---- | ------- | ------ |
| Generated HTML | The text and links of messages weren't escaped, so anyone could add tags (and scripts) to the result of `Message::html_text`, which may end in a web page. | Fixed, high (`1098b0d`) |
| Repeated messages | A captured packet sent again was processed every time. IDs are now remembered, and their parity and the padding are checked, as the protocol requires. | Fixed, medium (`b016ab4`) |
| Handshake | Two answers that nothing authenticates could stop the client: a `pq` without two factors panicked or never ended (`786533c`), and a short third answer panicked (`7158d57`). | Fixed, medium |
| Passwords (2FA) | `calculate_2fa` accepted values that prove nothing, panicked with others, and the secret exponent was random data sent by the server. | Fixed, medium (`6d2d911`) |
| Encrypted Turso sessions | After encrypting a session, or changing its key, 1 of 5 authorization keys and 162 of 300 access hashes were still readable in the file. | Fixed, medium (`c6432dd`) |
| Authorization key in `Debug` | The result of the handshake printed it. | Fixed, medium (`e06072f`) |
| Printing keys | There was disabled code to print them. Removed. | Fixed, low (`2463132`) |
| Nesting and packed data | Thousands of nested containers overflowed the stack, and 250 KB unpacked to 256 MB. Now limited to 8 levels and 64 MiB. Only the server can send them. | Fixed, low (`350ab6b`) |
| Nesting in Telegram's Markdown | Thousands of nested links overflowed the stack, which ends the process. | Fixed, medium (`5d0a1f8`) |
| Many unclosed `[` in Telegram's Markdown | The time is quadratic: 1.4 s for 8000 of them in a debug build. | Accepted, low: Telegram limits messages to 4096 characters |
| Time of messages | The time in their IDs isn't checked, although the protocol asks for it, because the local clock can be wrong. Repeated messages are still ignored. | Accepted, low |
| `unsafe` | Forbidden in the workspace, none in it. | OK |
| Checks of the Diffie-Hellman prime, `g` and ranges; constant-time exponentiation; RSA padding; message key | Compared with the documentation and with TDLib. | OK |
| Dependencies | `cargo deny check` passes, and `cargo update` had nothing to change. | OK |

## 5. Usability

| Area | Finding | Status |
| ---- | ------- | ------ |
| Decryption and CDN | The docs didn't say which fields are left unchecked after decrypting a message, or what the CDN support lacks (§8). | Fixed, low (`147e590`) |
| Docs | Described a workflow that publishes releases, WebSocket connections, and other things that don't exist. | Fixed, low (`f2dcaf5`) |
| `grammers-tl-gen` | Was the only crate without a README. | Fixed, low (`2cb3bdb`) |
| Errors | The ones above that were panics say what was unexpected. | OK |

## 6. Code quality, tests and hygiene

| Area | Finding | Status |
| ---- | ------- | ------ |
| Coverage | **39.1 % → 53.7 %** of lines (`scripts/coverage.sh`, without counting the new test server), and 291 → 390 tests. The client and the sender pool can now be tested against a local server. | OK |
| Gates | The 11 of `scripts/gates.sh` passed at the base and on the last code commit (`27d3165`), the quick ones before each commit. Tests over the three levels: **962 → 1226 passed**, 0 failed, 44 ignored (they need Telegram, measure time, or are examples of generated code). | OK |
| Flaky tests | `scripts/stress.sh 20` at the base and before each commit: no failures. | OK |
| Lints outside of the default features | The quick gate only checks the default ones, so 3 commits of this audit (`0efe48b`, `c6432dd`, `03c01c3`) added lints that only show with others. | Fixed, low (`723c8ec`, `81ad271`) |
| Unused code | `client/retry_policy.rs` was not part of the crate. | Fixed, low (`929cc9f`) |
| Commits | `aff2f92` also has the move of `updates_receiver.rs` to its folder, which should have been a commit of its own. | Accepted: history isn't rewritten |
| Repeated code | `upload_stream` and `upload_stream_with_options` share about 100 lines. | Accepted, low |

## 7. Architecture and layers

| Area | Finding | Status |
| ---- | ------- | ------ |
| Crate rules | `scripts/check_crates.py`: 8 crates follow `crates/README.md`. No new crates or dependencies between them. | OK |
| Sans-IO | `grammers-mtproto` and the message box have no IO. | OK |
| Clocks | The scheduler gets its clock from outside. `grammers-mtproto` and the message box read the one of the system. | Accepted, low: as upstream, and the tests don't depend on it |
| Module folders | `sender`, `sender_pool` and `updates_receiver` had no folder for their tests. | Fixed, low (`3680bf8`, `aff2f92`) |
| Fakes | Hand-written, no mock library. | OK |
| UI, domain and use cases | This is a library: there are none. | OK |

## 8. Left open

- **CDN downloads can't work with Telegram's CDN.** The keys that `help.getCdnConfig` returns
  were not used in the handshake with those datacenters, which don't have the usual ones.
  Done since the audit.
- **Banned channels in the lists of participants.** `Participant` always had a user, so
  they were skipped with a warning. Returning them changes a public type. Done since the audit.
- **Text in generated Markdown is not escaped.** Unlike with HTML, there's no harm beyond the
  format, and escaping everything makes ordinary messages harder to read. Done since the audit,
  only in the messages that need it.
- **Encryption keys from passphrases.** Encrypted sessions derived the key with SHA-256, which
  is fine for random keys and weak for passwords. A slow function is a new dependency and a
  new format. Done since the audit.
- **Sounds of notifications.** `NotifySettings` had no place for them. Whether saving the
  settings reset them can't be known without asking Telegram. Done since the audit.
- **Rebuilding Turso databases is experimental in Turso itself.** The alternative is to not
  offer encryption for them.
- **Publishing.** There's no workflow for it, releases are manual.
- **Tests of the types that only show data.** Channels, groups, buttons, reactions,
  inline queries and others have no tests (0 % in the coverage). They were read; most of them are
  accessors.

## 9. Re-running the audit

```sh
scripts/gates.sh
scripts/stress.sh 20
scripts/coverage.sh       # with Arch's Rust: LLVM_COV=/usr/bin/llvm-cov LLVM_PROFDATA=/usr/bin/llvm-profdata

# Each program is built twice, with path dependencies on a worktree of the base and on this one.
scripts/measure.py -n 30 'base=base/peers b.db' 'new=new/peers n.db'
scripts/measure.py -n 10 'base=base/upload' 'new=new/upload'
scripts/measure.py -n 20 'base=base/download b.bin' 'new=new/download n.bin'
scripts/measure.py -n 20 'base=base/parse html long.txt 2000' 'new=new/parse html long.txt 2000'
unshare -rn scripts/measure.py -n 30 'tdlib=bench-tdl start td' 'grammers=bench-gram start gr'
```

The programs aren't in the repository, so that it doesn't depend on TDLib. Each is short:

- `peers`: `erase(SqliteSession)`, then 50 calls to `cache_peers` with 100 channels each.
- `upload`: 128 `SaveBigFilePart` of 512 KiB of random data, each with `Encrypted::push` and
  `finalize` in a `DequeBuffer`.
- `download`: `Client::download_media` of 128 MiB from a server in the same process, like
  `src/test_server.rs` of the client.
- `parse`: a parser called on a file many times. The long text repeats sentences with bold, italic,
  code, links and strikethrough, Cyrillic and emoji, up to 291 entities.
- `start`: for grammers, `SqliteSession`, `SenderPool`, `Client` and `stream_updates`; for TDLib,
  `setTdlibParameters` with all its databases until `authorizationStateWaitPhoneNumber`. Without
  `unshare -rn`, both contact Telegram.
- TDLib's cryptography: `cmake -DCMAKE_BUILD_TYPE=Release` and the targets `bench_crypto` and
  `bench_handshake` of its source. They use 64 bytes and 8 KiB, and primes near 10⁹.
