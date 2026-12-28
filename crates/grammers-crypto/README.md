# grammers-crypto

This library contains several methods to encrypt and decrypt data going to
and coming from Telegram. In particular, it offers an interface around the
AES-IGE mode, DH/RSA/2FA SRP math, and an opt-in `aead` feature
(`ChaCha20-Poly1305` sealed envelopes with `Zeroizing` key material).
