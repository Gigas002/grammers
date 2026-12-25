# Dependencies

## aes

Needed for its AES-256 cipher, which is used to build the AES-IGE and AES-CTR modes used by Telegram.

## crypto-bigint

Constant-time, stack-allocated big integer arithmetic (`U2048`, `U4096`, Montgomery form) used for
Telegram's RSA encryption, Diffie-Hellman auth-key exchange, and 2FA SRP verification.

## crypto-primes

Deterministic Baillie-PSW (`BPSW21`) safe-prime verification on `crypto-bigint` integers for
Diffie-Hellman and 2FA SRP prime validation.

## ctr

Used for the AES-CTR mode needed for the obfuscated MTProto transport and MTProxy.

## getrandom

Used to generate secure padding when encrypting outgoing messages.

## hmac

Used for methods relied on by the 2-factor authentication offered by Telegram.

## pbkdf2

Used for methods relied on by the 2-factor authentication offered by Telegram.

## sha1

Used in certain functions that require a certain AES key or auth-key hash.

## sha2

Used for calculating the AES key given an authorization key, and also for 2FA.

## zeroize

Wipes sensitive key material (`AuthKey`, RSA temp keys, DH shared secrets, 2FA password hashes)
from memory when dropped.

## bencher

Used for benchmarking the encryption and decryption methods.

## toml

Used to test that this file lists all dependencies from `Cargo.toml`.
