# Plan: parity with TDLib

## Goal

An application written in Rust can do with grammers all that it could do with TDLib, or more,
without a C++ library. It's done when [PARITY.md](PARITY.md) has nothing that is missing or only
partly there. When this was written, of the 1,147 functions of TDLib 233 were covered, 23 partly,
851 were missing, and 40 didn't apply here.

## Decisions

Asked:

- Downloads from the CDN do what TDLib does, behind the `cdn` feature.
- Encrypted sessions derive their key with Argon2id, and older ones are converted when opened.
- Participants can be users or chats.
- The list of what's missing comes first, then secret chats, the local message store, and
  encrypted group calls.
- Parity means a typed method or a local feature with the same effect, whatever its name. What only
  exists for TDLib's own design is listed as not applicable, with the reason.
- One crate for each large part: `grammers-secret`, `grammers-store` and `grammers-e2e`.
- The work is in `feat/tdlib-parity`, and stops at this plan until it's reviewed.
- TDLib has no audio and video of calls, and they aren't in this plan. They are meant to be written
  in Rust later, instead of depending on C++ code such as `ntgcalls`.
- What `tgrs` already uses comes before the rest (milestone 2a), in `feat/client-gaps`.

Chosen (each goes to [DECISIONS.md](DECISIONS.md) with the step that needs it):

- Everything new is behind a feature of `grammers-client` that is off by default, as until now.
- What exists is completed first (milestone 2), because it's what applications already use.
- `grammers-secret` and `grammers-e2e` do no I/O, like `grammers-mtproto`: they receive bytes and
  return what has to be sent and saved. So all of the cryptography can be tested without Telegram.
- Secret chats are saved in the session, next to the other keys and encrypted like them, and not in
  the store. They work without a store, which only adds their history.
- The store saves messages as Telegram sent them, with the columns needed to find them. A new layer
  of the API then needs no migration.
- An encrypted store seals the messages with `grammers_crypto::aead`, as sessions do, instead of
  using SQLCipher as TDLib does. That avoids a C library, but the text can't be in SQLite's index,
  so 4.1 measures how to search it.
- Methods that only official apps can use come last (16.7), since they can't be tried here.

## Interface

The names may change when each step is written. All of it is new, so nothing breaks unless noted.

```rust
// Milestone 2: what InputMessage and the methods next to it couldn't do.
InputMessage::new().text("…")
    .reply(ReplyTo::message(id).quote("…").in_chat(other)).topic(id)
    .send_as(channel).effect(id).protected(true);
client.forward_messages_with_options(to, &ids, from, ForwardOptions::new().hide_sender(true));
client.delete_messages_with_options(peer, &ids, DeleteOptions::new().only_for_me(true));

// Milestone 3, feature `secret-chats`. The session keeps the keys.
let secret = SecretChats::new(&client, session);
let chat = secret.request(user).await?;
while let Some(event) = secret.handle(&update).await? { /* Accepted, Message, Read, Closed… */ }
chat.send_message("…").await?;
chat.set_ttl(Duration::from_secs(60)).await?;
chat.key_emoji();

// Milestone 4, feature `store`.
let store = MessageStore::open_encrypted("messages.db", passphrase).await?;
store.apply(&update).await?;
store.iter_messages(peer);
store.search("words").in_chat(peer);
let id = store.outbox(&client).send(peer, message).await?;   // sent again after a restart

// Milestone 5, feature `conference-calls`.
let call = client.create_conference().await?;
call.invite(user).await?;
let packet = call.encrypt(channel, &frame)?;
call.emoji();
```

**Files**: the store is one SQLite database, where the application says, with permissions for the
user only. Secret chats add tables to the session, which goes to version 4.

## Architecture

| Crate | Module | Responsibility |
| ----- | ------ | -------------- |
| `grammers-tl-types` | `secret`, `e2e` | Types of secret chats and of encrypted calls, each apart because their names repeat |
| `grammers-secret` | `exchange/` | Agreeing on keys, and replacing them |
| `grammers-secret` | `cipher/`, `file/` | Encrypting messages and files |
| `grammers-secret` | `chat/` | State of a chat: numbers of messages, gaps, layers |
| `grammers-session` | `secret_chats/` | `SecretChatStorage`, for all the sessions |
| `grammers-store` | `schema/`, `messages/`, `chats/`, `search/`, `outbox/` | Everything that is kept |
| `grammers-e2e` | `keys/`, `cipher/`, `trie/`, `chain/`, `call/` | tde2e: keys, packets, blockchain and emoji |
| `grammers-e2e` | `private_call/` | Keys and emoji of calls between two people |
| `grammers-client` | `client/secret_chats/`, `client/store/`, `client/conference/` | Connecting them with Telegram |
| `grammers-client` | one module for each area of milestones 6 to 16 | Typed methods |

**Crate rules** (changed in [crates/README.md](../crates/README.md) when each crate is made):

| Crate | Depends on | Restricted dependencies |
| ----- | ---------- | ----------------------- |
| `grammers-secret` | `grammers-crypto`, `grammers-tl-types` | |
| `grammers-store` | `grammers-crypto`, `grammers-session`, `grammers-tl-types` | `rusqlite` |
| `grammers-e2e` | `grammers-crypto`, `grammers-tl-types` | |
| `grammers-client` | also the three above, all optional | |

`grammers-client` "never" has secret chats according to that file. This changes with 3.10.

**Features** of `grammers-client`, all off by default: `secret-chats`, `store`,
`encrypted-storage` (for both the session and the store), `conference-calls`, and the ones of the
later milestones: `messages-extended`, `profile`, `files-extended`, `payments`, `web-apps`,
`business`, `communities`, `newsfeed`, `compose`, `gifts`, `premium`, `statistics`, `sponsored`,
`wallet`, `passport`, `localization`, `push`. Others go to features that exist, such as
`peer-admin` and `stickers`.

**Dependencies**, only for `grammers-e2e`:

| Crate | Version | For | Instead of |
| ----- | ------- | --- | ---------- |
| `ed25519-dalek` | 3.0 | Signatures of blocks and packets | `ring`, which has C and assembly |
| `x25519-dalek` | 3.0 | Shared secrets | |
| `hmac` | 0.13 | Deriving keys (already used by `grammers-crypto`) | |
| `cbc` | 0.2 | AES-CBC on the `aes` that's already used | Writing it by hand |

## Risks and unknowns

| Risk | Spike step | Decides |
| ---- | ---------- | ------- |
| The generator makes one set of modules, and names of secret chats repeat those of the API (`MessageEntity`, `DocumentAttribute`) | 3.1 | Modules of their own in `grammers-tl-types`, or a crate |
| Searching in an encrypted store without a readable index | 4.1 | Decrypting while searching, or an index with hashed words. A million messages have to be searched in less than a second |
| `ed25519-dalek` has to give the same keys as TDLib when an Ed25519 key is used for X25519 | 5.1 | Whether its conversion can be used |
| Secret chats and encrypted calls can't be tried with Telegram's servers from the tests | 3.15, 5.12 | Both are tested against TDLib's own code, in a scratch directory. A test with real accounts is up to the user |
| Methods for new parts of the API (communities, newsfeed, wallet) are only documented by TDLib's code, and may still change | 13.1, 15.1 | Whether to wait until they're stable |

## Milestones and steps

Each step is one commit that passes `scripts/gates.sh quick`; the full `scripts/gates.sh` runs
before a push. Each one also updates the rows of [PARITY.md](PARITY.md) that it changes, and the
documentation of its feature.

### 1. What the audit left open

- [x] 1.1 `Participant` can be a channel; test: list with a banned channel; done when it's not
  skipped.
- [x] 1.2 RSA keys in PEM format and their fingerprints; test: a key of `help.getCdnConfig`.
- [x] 1.3 Authorization keys for the CDN in `grammers-mtproto`, and connections to its datacenters
  in `grammers-mtsender`; test: both sides of the handshake.
- [x] 1.4 Downloads from the CDN with its keys, for files of any size; test: files of several
  sizes from a server in the same process.
- [x] 1.5 Argon2id for encrypted sessions, and conversion of older ones; test: a session of each
  older version is opened.
- [x] 1.6 The list of what's missing: [PARITY.md](PARITY.md).

### 2. Complete what exists

- [x] 2.1 Sign in with a code that was sent by email; test: `sign_in` sends it as such when
  Telegram said that it was; done when accounts with a login email can sign in.
- [x] 2.2 `ReplyTo`, with quotes, other chats and stories; test: request of each kind.
- [x] 2.3 Topics, sending as a channel, effects and protected content in `InputMessage` and in
  albums; test: requests.
- [x] 2.4 `ForwardOptions`: without sender or captions, silent, scheduled, in a topic; test:
  requests, and that the messages are still returned in their place.
- [x] 2.5 Options for deleting messages only for oneself, and for pinning with a notification or
  only on one side; test: requests.
- [x] 2.6 Sounds in `NotifySettings` (breaking: new field), and the list of saved sounds; test:
  settings that are read and saved again don't change.
- [x] 2.7 Escape what looks like formatting in the Markdown that's generated; test: texts parsed
  again are the same, for random texts and entities.
- [x] 2.8 `Client::download_media` and its simultaneous parts also use the CDN; test: file from the
  CDN with 4 parts at once.
- [x] 2.9 Several connections for downloads and uploads, as many as TDLib; measure: 128 MiB from a
  server in the same process that waits before each answer; done when it's faster, or dropped with
  the numbers in DECISIONS.md.
- [x] 2.10 MTProto proxies that imitate TLS (secrets that start with `ee`); test: a server in the
  same process that checks the first message and answers.
- [x] 2.11 Find where a quote is in a text; test: the same results as the algorithm of TDLib, which has no
  tests for it.

### 2a. What tgrs uses

The functions of TDLib that `tgrs` uses and had to do with raw requests. They are steps of later
milestones that are done before: the number after the arrow says which one, and its other functions
stay there.

- [x] 2a.1 Name, biography and username (→ 8.1), and the full information of users, groups and
  channels (→ 7.1), in feature `profile`; test: requests, and an answer of each kind.
- [x] 2a.2 Blocked people (→ 8.4), in feature `contacts`; test: lists of several pages.
- [x] 2a.3 Archive, pinned and unread chats, also in folders (→ 6.5, 7.6), in feature `folders`;
  test: requests, and that folders keep the rest of their chats.
- [x] 2a.4 Drafts (→ 6.2), in feature `drafts`; test: a draft that is saved and read again is the
  same message.
- [x] 2a.5 Messages of a topic or a thread (→ 6.7), in feature `topics`; test: pages in both
  orders.
- [x] 2a.6 Links to messages (→ 6.4), in feature `message-links`; test: every kind of link that
  TDLib makes.
- [x] 2a.7 Reactions that can be added to a message (→ 6.6), in feature `reactions`; test: each
  rule of TDLib.
- [x] 2a.8 Deleting a history, and views and reading up to a message (→ 6.1); test: requests for
  each kind of chat.
- [x] 2a.9 Signing up (→ 8.3), in feature `auth-extended`; test: from the code to the account.
- [x] 2a.10 Being online, sensitive content, and when contacts join (→ 8.6), in feature
  `account-settings`; test: requests.
- [x] 2a.11 Sponsored messages (→ 14.7), in feature `sponsored`; test: requests, and each answer to
  a report.
- [x] 2a.12 Downloaded files that are kept, with their size and limits (→ 9.3), in feature
  `file-cache`; test: limits of size, age and number, and files that aren't its own stay.

Searching the known chats by name (4.10) is the only one left, as it needs the store.

### 3. Secret chats

- [ ] 3.1 Spike: generate the types of secret chats, from Telegram's documentation of their schema,
  apart from those of the API; done when both compile, and it's decided where they go.
- [ ] 3.2 Feature `tl-secret` of `grammers-tl-types`; test: messages of each layer from 8 to 144
  are read and written.
- [ ] 3.3 Crate `grammers-secret` with the encryption of messages (MTProto 2.0, and reading 1.0);
  test: vectors made with TDLib, changed bytes, wrong lengths of padding.
- [ ] 3.4 Agreeing on a key: check the numbers of `messages.getDhConfig`, request, accept, and
  compare fingerprints; test: two sides, and values that aren't safe.
- [ ] 3.5 Numbers of messages: repeated ones are ignored, and those from the wrong side or that go
  back close the chat; test: each case.
- [ ] 3.6 Gaps: ask for what's missing, send it again when asked, with TDLib's limit of 1,000; test:
  messages in any order and lost ones.
- [ ] 3.7 New keys after 100 messages or a week; test: both sides start at once, one stops halfway,
  old key deleted.
- [ ] 3.8 Files: encryption with their own key, and its fingerprint; test: vectors of TDLib, sizes
  around a block.
- [ ] 3.9 `SecretChatStorage` in `grammers-session`, for all of its sessions, encrypted with
  `encrypted-storage` (version 4); test: reopened, converted from 3, and stopped between saving and
  confirming to Telegram.
- [ ] 3.10 Feature `secret-chats`: request, accept and close; test: two clients through a server in
  the same process.
- [ ] 3.11 Send and receive text with formatting, replies and albums; test: the same.
- [ ] 3.12 Photos, videos, documents, voice, stickers, places and contacts; test: a file is sent and
  downloaded.
- [ ] 3.13 Messages that delete themselves, marking as read, deleting, typing and screenshots; test:
  the same, with a clock of the test.
- [ ] 3.14 The image and emoji of the key; test: vectors of TDLib.
- [ ] 3.15 Try it against TDLib's code in a scratch directory: key, messages, files and new keys in
  both directions; done when nothing differs, and an example is in the documentation.

### 4. Local message store

- [ ] 4.1 Spike: a million messages, search for a word in each option; measure: time and size;
  done when DECISIONS.md has the numbers.
- [ ] 4.2 Crate `grammers-store`: opening, versions and migration; test: file of a newer version,
  permissions, interrupted migration.
- [ ] 4.3 Messages: save, read, edit and delete, by chat and number; test: also those that repeat.
- [ ] 4.4 Chats: order, pinned, folder, unread count and last message; test: order after each kind
  of update.
- [ ] 4.5 Encryption, with a changed passphrase; test: no text of a message is in the file.
- [ ] 4.6 Search for text and by kind of media; test: several languages, and prefixes of words.
- [ ] 4.7 Feature `store`: `MessageStore::apply` for each update; test: the same updates twice, or
  after a gap.
- [ ] 4.8 History from the store, and from Telegram where there are holes; test: holes at both ends
  and in the middle.
- [ ] 4.9 Messages that wait to be sent, sent again after a restart and only once; test: stopped at
  each point.
- [ ] 4.10 Search chats and contacts by name; test: words in any order, and without accents.
- [ ] 4.11 What was used lately: found and opened chats, inline bots, hashtags and tags.
- [ ] 4.12 Data of the application for a chat, local messages, and the last keyboard of a bot.
- [ ] 4.13 Delete what has expired, limits of size and age, and statistics; test: with a clock of
  the test.
- [ ] 4.14 Messages of secret chats, and searching them; test: deleted ones leave nothing.
- [ ] 4.15 Measure against TDLib: opening, saving 100,000 messages, listing chats and searching.

### 5. Encrypted group calls

- [ ] 5.1 Spike: keys, signatures and shared secrets compared with TDLib's; done when 1,000 random
  ones are the same.
- [ ] 5.2 Crate `grammers-e2e`, with its types (feature `tl-e2e`) and keys; test: vectors of 5.1.
- [ ] 5.3 Encrypting data and headers; test: `EncryptionTestVectors.h` of TDLib.
- [ ] 5.4 The trie that holds the state, and its proofs; test: random changes against a map.
- [ ] 5.5 Check and apply blocks; test: each rule broken once (height, hash, signature, permission,
  participants).
- [ ] 5.6 Make blocks for joining, adding and removing, with a new shared key; test: two make one at
  once.
- [ ] 5.7 Packets: several keys at once (15 at most, as in TDLib), signatures, and repeated ones
  refused; test: vectors, reordered and repeated packets.
- [ ] 5.8 Emoji of the call in two phases; test: a participant that reveals something else.
- [ ] 5.9 Random and cut input to every parser; test: no panics, and memory stays within limits.
- [ ] 5.10 Feature `conference-calls`: create, join, invite, decline, remove, and follow the
  blockchain; test: three clients through a server in the same process.
- [ ] 5.11 Keys and emoji of calls between two people; test: two sides, and vectors of TDLib.
- [ ] 5.12 Try it against TDLib's `tde2e` in a scratch directory, and measure packets each second.

### 6 to 16. Typed methods

These are long but simple: each method makes one or a few requests, and returns types of its own.
A step here is a group of rows of [PARITY.md](PARITY.md), which is split into commits when it
starts. Each method has a test for its request and for reading an answer. The number of functions
is in parentheses, and includes those that are partly there.

**6. Messages** (76)

- [ ] 6.1 Reading: views, read marks up to a message, who read it and when, threads
- [ ] 6.2 Drafts, sending as, effects, checks of facts, deleting by date
- [ ] 6.3 Counts, calendar and positions; calls, places, tags and public posts in searches
- [ ] 6.4 Links to messages, previews and Instant View
- [ ] 6.5 Pinned, unread and most used chats; searching public chats
- [ ] 6.6 Reactions and tags of saved messages
- [ ] 6.7 The rest of forum topics, topics of saved messages, and messages to channels
- [ ] 6.8 Updates of channels that are open but not joined
- [ ] 6.9 What can be done with a message, and entities found in a text, without asking Telegram
- [ ] 6.10 Importing history

**7. Groups and channels** (83)

- [ ] 7.1 Full information of users, groups and channels
- [ ] 7.2 Photo, colors, timer, protected content, place
- [ ] 7.3 Members: adding, tags, giving the ownership
- [ ] 7.4 All the switches of supergroups and channels, and usernames
- [ ] 7.5 The rest of invite links and join requests
- [ ] 7.6 The rest of folders, and the archive
- [ ] 7.7 Similar chats, checks of usernames, and lists of own channels
- [ ] 7.8 Spam reports, and suggested posts

**8. Account, profile and contacts** (63)

- [ ] 8.1 Name, biography, photo, username, birthday, colors, status and music
- [ ] 8.2 Password: setting it without raw types, email, recovery and reset
- [ ] 8.3 Phone number, terms, signing up, and deleting the account
- [ ] 8.4 Blocking people
- [ ] 8.5 The rest of contacts: by number, close friends, notes, suggested photos
- [ ] 8.6 Timers, sensitive content, and exceptions of notifications

**9. Files, stickers and emoji** (67)

- [ ] 9.1 Identifiers of files as text, compatible with those of bots
- [ ] 9.2 List of downloads that continues after a restart (needs `store`)
- [ ] 9.3 Size and cleaning of downloaded files; statistics of the network; automatic downloads
- [ ] 9.4 Favorite, recent, trending and archived stickers, and search
- [ ] 9.5 Emoji: search, categories, animated and custom ones
- [ ] 9.6 Creating and editing sticker sets
- [ ] 9.7 Thumbnails of maps

**10. Bots** (86)

- [ ] 10.1 Commands, menu, name, descriptions, photo and rights
- [ ] 10.2 Payments: invoices, forms, shipping, receipts and refunds
- [ ] 10.3 Games, and buttons that ask for the password
- [ ] 10.4 Web apps, and the menu of attachments
- [ ] 10.5 Signing in to websites
- [ ] 10.6 Prepared messages and buttons, and sharing users and chats
- [ ] 10.7 Previews, verification, usernames, and bots managed by others

**11. Business** (53)

- [ ] 11.1 Messages and stories of a connected account
- [ ] 11.2 Quick replies
- [ ] 11.3 Hours, place, greeting, away message and links
- [ ] 11.4 Connected bots

**12. Calls and stories** (43)

- [ ] 12.1 Scheduled video chats, screen sharing, and joining as a channel
- [ ] 12.2 Messages, reactions and streams in calls
- [ ] 12.3 Live stories
- [ ] 12.4 Areas and music of stories, albums, search, interactions and reports

**13. Communities, newsfeed and newer parts** (67)

- [ ] 13.1 Spike: which of them are documented and stable
- [ ] 13.2 Communities
- [ ] 13.3 Newsfeed
- [ ] 13.4 Writing with artificial intelligence, and rich messages
- [ ] 13.5 Messages that only one person sees, and welcome messages
- [ ] 13.6 Widgets

**14. Gifts, Stars, Premium and statistics** (125)

- [ ] 14.1 Stars: balance, transactions, subscriptions, paid messages, media and reactions
- [ ] 14.2 Gifts: list, sending, upgrading, transferring, selling
- [ ] 14.3 Gifts: collections, auctions and offers
- [ ] 14.4 Premium: features, codes and giveaways
- [ ] 14.5 Boosts, and affiliate programs
- [ ] 14.6 Statistics and revenue
- [ ] 14.7 Sponsored chats in the search

**15. TON wallet and Passport** (52)

- [ ] 15.1 Spike: what the wallet needs besides requests, such as keys and signatures
- [ ] 15.2 Wallet: state, transfers, backup, staking
- [ ] 15.3 TON Connect, and buying
- [ ] 15.4 Passport

**16. Support for applications, and the network** (66)

- [ ] 16.1 Countries and phone numbers; links of every kind
- [ ] 16.2 Texts of the interface
- [ ] 16.3 Backgrounds and themes
- [ ] 16.4 Push notifications, and grouping notifications (needs `store`)
- [ ] 16.5 Temporary keys for connections, and finding addresses when Telegram is blocked
- [ ] 16.6 Proxies that are a web page
- [ ] 16.7 Methods only for official apps and for Telegram's support

### 17. Hardening, docs, audit

- [ ] 17.1 [PARITY.md](PARITY.md) again, with the TDLib and the layer of that moment
- [ ] 17.2 Error paths and ARCHITECTURE.md §8 checklist
- [ ] 17.3 README and examples match the library
- [ ] 17.4 Audit (docs/agents/AUDIT.md) → docs/AUDIT.md, with benchmarks against TDLib again
- [ ] 17.5 Release prep (docs/agents/RELEASE.md), no tag

## Verification

| Milestone | Checked by hand | Measured (scripts/measure.py) |
| --------- | --------------- | ----------------------------- |
| 1 | A session with 5,000 peers made by the previous version is opened, with the right and a wrong passphrase | Opening it: 107 ms the first time, then 91 ms |
| 2 | Program that sends each kind of message to a server in the same process | Downloads with one and several connections |
| 3 | Messages, files and new keys between grammers and TDLib's code | Encrypting 10,000 messages, and a file of 128 MiB |
| 4 | Program stopped with `kill -9` while it saves and sends; nothing lost or repeated | Opening, saving, listing and searching, against TDLib |
| 5 | A call between grammers and TDLib's `tde2e` | Packets each second, against TDLib |
| 6 to 16 | The example of each feature against a server in the same process | — |

With real accounts, only the user can try it: tests never contact Telegram.

## Progress

- [x] 1.1 participants (`2da3ef4`): `Participant.peer`, breaking.
- [x] 1.2 RSA keys (`6f98baa`).
- [x] 1.3 keys and connections for the CDN (`e809bb3`, `f76bc5a`): a datacenter of the CDN is told
  apart from the normal one with the same number, so 2.9 has to keep that.
- [x] 1.4 downloads from the CDN (`4d5e4b4`, `d8409f3`): the counter of the CDN's encryption was
  also wrong (`cf3834b`). `Client::download_media_with_cdn` came with 2.8.
- [x] 1.5 Argon2id (`53f4c41`, `2b27994`): the session is version 3. Opening an encrypted one takes
  about 90 ms instead of 3 ms, and 2 s without optimizations.
- [x] 1.6 the list, in the commit of this plan.
- [x] 2.1 email codes (`b332276`, `e5d93a6`): also adding the email that Telegram asks for, breaking.
- [x] 2.2 `ReplyTo` (`5955216`).
- [x] 2.3 `SendOptions`, for messages (`a69de54`), albums (`1fdc8c7`) and inline results (`479e38e`).
- [x] 2.4 `ForwardOptions` (`1f5c211`).
- [x] 2.5 deleting and pinning (`eeaa355`): deleting only for oneself is an error where Telegram would
  do it for everyone.
- [x] 2.6 sounds (`95a06a7`), breaking.
- [x] 2.7 Markdown (`595ce16`, `8462c83`): only what needs it is escaped.
- [x] 2.8 media from the CDN (`0df91c3`).
- [x] 2.9 connections for files (`c407d61`): faster, with the numbers in DECISIONS.md.
- [x] 2.10 proxies that imitate TLS (`0c6314a`, `c68692c`), and changing the proxies while connected
  (`b70b499`), which TDLib could do too.
- [x] 2.11 `find_quote` (`fbdd12c`).
- [x] 2a.1 profiles (`3a76601`).
- [x] 2a.2 blocked people (`b5de23b`).
- [x] 2a.3 archive, pinned and unread chats (`f938e3e`).
- [x] 2a.4 drafts (`edd5c95`).
- [x] 2a.5 messages of topics and threads (`fb96e97`).
- [x] 2a.6 links to messages (`5aa53dc`).
- [x] 2a.7 reactions that can be added (`8dfa191`).
- [x] 2a.8 histories (`ed16051`): also what's in a message, such as a voice note, as seen.
- [x] 2a.9 signing up (`8098ff7`), breaking.
- [x] 2a.10 options kept by Telegram (`a77915b`).
- [x] 2a.11 sponsored messages (`f62ee2d`): also in videos and in the feed, which are
  the same requests.
- [x] 2a.12 downloaded files (`1e13856`).
