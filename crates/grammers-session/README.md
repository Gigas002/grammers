# grammers-session

This library contains the `Session` trait and several session storages
(`MemorySession`, `SqliteSession`, and optional `TursoSession`).

Sessions are used to remember the authorization key and home server address,
to prevent having to create a new key and login every single time (which is
an expensive process). Enable the opt-in `encrypted-storage` feature to seal
persisted auth keys and peer access hashes at rest with `ChaCha20-Poly1305`
(`open_encrypted` and `rotate_encryption_key`).
