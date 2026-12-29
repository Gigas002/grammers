use super::*;

/// Telegram's standard 2048-bit safe prime used for MTProto DH / 2FA SRP (`g = 3`).
const TELEGRAM_SAFE_PRIME: [u8; 256] = [
    0xc7, 0x1c, 0xae, 0xb9, 0xc6, 0xb1, 0xc9, 0x04, 0x8e, 0x6c, 0x52, 0x2f, 0x70, 0xf1, 0x3f, 0x73,
    0x98, 0x0d, 0x40, 0x23, 0x8e, 0x3e, 0x21, 0xc1, 0x49, 0x34, 0xd0, 0x37, 0x56, 0x3d, 0x93, 0x0f,
    0x48, 0x19, 0x8a, 0x0a, 0xa7, 0xc1, 0x40, 0x58, 0x22, 0x94, 0x93, 0xd2, 0x25, 0x30, 0xf4, 0xdb,
    0xfa, 0x33, 0x6f, 0x6e, 0x0a, 0xc9, 0x25, 0x13, 0x95, 0x43, 0xae, 0xd4, 0x4c, 0xce, 0x7c, 0x37,
    0x20, 0xfd, 0x51, 0xf6, 0x94, 0x58, 0x70, 0x5a, 0xc6, 0x8c, 0xd4, 0xfe, 0x6b, 0x6b, 0x13, 0xab,
    0xdc, 0x97, 0x46, 0x51, 0x29, 0x69, 0x32, 0x84, 0x54, 0xf1, 0x8f, 0xaf, 0x8c, 0x59, 0x5f, 0x64,
    0x24, 0x77, 0xfe, 0x96, 0xbb, 0x2a, 0x94, 0x1d, 0x5b, 0xcd, 0x1d, 0x4a, 0xc8, 0xcc, 0x49, 0x88,
    0x07, 0x08, 0xfa, 0x9b, 0x37, 0x8e, 0x3c, 0x4f, 0x3a, 0x90, 0x60, 0xbe, 0xe6, 0x7c, 0xf9, 0xa4,
    0xa4, 0xa6, 0x95, 0x81, 0x10, 0x51, 0x90, 0x7e, 0x16, 0x27, 0x53, 0xb5, 0x6b, 0x0f, 0x6b, 0x41,
    0x0d, 0xba, 0x74, 0xd8, 0xa8, 0x4b, 0x2a, 0x14, 0xb3, 0x14, 0x4e, 0x0e, 0xf1, 0x28, 0x47, 0x54,
    0xfd, 0x17, 0xed, 0x95, 0x0d, 0x59, 0x65, 0xb4, 0xb9, 0xdd, 0x46, 0x58, 0x2d, 0xb1, 0x17, 0x8d,
    0x16, 0x9c, 0x6b, 0xc4, 0x65, 0xb0, 0xd6, 0xff, 0x9c, 0xa3, 0x92, 0x8f, 0xef, 0x5b, 0x9a, 0xe4,
    0xe4, 0x18, 0xfc, 0x15, 0xe8, 0x3e, 0xbe, 0xa0, 0xf8, 0x7f, 0xa9, 0xff, 0x5e, 0xed, 0x70, 0x05,
    0x0d, 0xed, 0x28, 0x49, 0xf4, 0x7b, 0xf9, 0x59, 0xd9, 0x56, 0x85, 0x0c, 0xe9, 0x29, 0x85, 0x1f,
    0x0d, 0x81, 0x15, 0xf6, 0x35, 0xb1, 0x05, 0xee, 0x2e, 0x4e, 0x15, 0xd0, 0x4b, 0x24, 0x54, 0xbf,
    0x6f, 0x4f, 0xad, 0xf0, 0x34, 0xb1, 0x04, 0x03, 0x11, 0x9c, 0xd8, 0xe3, 0xb9, 0x2f, 0xcc, 0x5b,
];

#[test]
fn check_dh_prime_accepts_telegram_safe_prime() {
    assert!(check_dh_prime(&TELEGRAM_SAFE_PRIME, 3));
    assert!(check_dh_prime(&TELEGRAM_SAFE_PRIME, 4));
}

#[test]
fn known_prime_is_safe() {
    assert_eq!(KNOWN_PRIME, U2048::from_be_slice(&TELEGRAM_SAFE_PRIME));
    assert!(is_prime(Flavor::Safe, &KNOWN_PRIME));
}

#[test]
fn check_dh_prime_rejects_invalid_inputs() {
    // Wrong length.
    assert!(!check_dh_prime(&TELEGRAM_SAFE_PRIME[..255], 3));
    assert!(!check_dh_prime(&[], 3));

    // Unsupported generator values.
    assert!(!check_dh_prime(&TELEGRAM_SAFE_PRIME, 1));
    assert!(!check_dh_prime(&TELEGRAM_SAFE_PRIME, 8));
    assert!(!check_dh_prime(&TELEGRAM_SAFE_PRIME, -3));

    // Bit width < 2048 (MSB cleared).
    let mut short_bits = TELEGRAM_SAFE_PRIME;
    short_bits[0] &= 0x7f;
    assert!(!check_dh_prime(&short_bits, 3));

    // Even (composite) candidate.
    let mut even = TELEGRAM_SAFE_PRIME;
    even[255] &= !1;
    assert!(!check_dh_prime(&even, 4));

    // Odd composite candidate (TELEGRAM_SAFE_PRIME + 2 is composite).
    let mut composite = TELEGRAM_SAFE_PRIME;
    composite[255] = composite[255].wrapping_add(2);
    assert!(!check_dh_prime(&composite, 4));

    // Generator residue mismatch: TELEGRAM_SAFE_PRIME mod 8 == 3 (not 7), so g=2 must fail.
    assert!(!check_dh_prime(&TELEGRAM_SAFE_PRIME, 2));
}

#[test]
fn modpow_key_agreement_matches() {
    let a = std::array::from_fn(|i| ((i as u8).wrapping_mul(37)).wrapping_add(11));
    let b = std::array::from_fn(|i| ((i as u8).wrapping_mul(53)).wrapping_add(29));

    let g_a = modpow_u32(3, &a, &TELEGRAM_SAFE_PRIME).expect("odd prime");
    let g_b = modpow_u32(3, &b, &TELEGRAM_SAFE_PRIME).expect("odd prime");

    assert!(check_g_in_safety_range(&g_a, &TELEGRAM_SAFE_PRIME));
    assert!(check_g_in_safety_range(&g_b, &TELEGRAM_SAFE_PRIME));

    let shared_ab = modpow(&g_b, &a, &TELEGRAM_SAFE_PRIME).expect("shared secret ab");
    let shared_ba = modpow(&g_a, &b, &TELEGRAM_SAFE_PRIME).expect("shared secret ba");
    assert_eq!(*shared_ab, *shared_ba);
}

#[test]
fn modpow_rejects_even_prime_and_oversized_base() {
    let mut even_prime = TELEGRAM_SAFE_PRIME;
    even_prime[255] &= !1;
    let exp = [1u8; 256];

    assert!(modpow(&[3], &exp, &even_prime).is_none());
    assert!(modpow_u32(3, &exp, &even_prime).is_none());

    let oversized = [1u8; 257];
    assert!(modpow(&oversized, &exp, &TELEGRAM_SAFE_PRIME).is_none());
}

#[test]
fn safety_range_enforces_exact_bounds() {
    assert!(!check_g_in_safety_range(&[], &TELEGRAM_SAFE_PRIME));
    assert!(!check_g_in_safety_range(&[1u8; 257], &TELEGRAM_SAFE_PRIME));
    assert!(!check_g_in_safety_range(&[0u8; 256], &TELEGRAM_SAFE_PRIME));
    assert!(!check_g_in_safety_range(&[1], &TELEGRAM_SAFE_PRIME));
    assert!(!check_g_in_safety_range(
        &TELEGRAM_SAFE_PRIME,
        &TELEGRAM_SAFE_PRIME
    ));

    // Exact lower bound 2^(2048-64) is excluded; +1 is included.
    let p = U2048::from_be_slice(&TELEGRAM_SAFE_PRIME);
    let safety = U2048::ONE.shl_vartime(2048 - 64);
    let lower: [u8; 256] = safety.to_be_bytes().into();
    assert!(!check_g_in_safety_range(&lower, &TELEGRAM_SAFE_PRIME));
    let just_above_lower: [u8; 256] = safety.wrapping_add(&U2048::ONE).to_be_bytes().into();
    assert!(check_g_in_safety_range(
        &just_above_lower,
        &TELEGRAM_SAFE_PRIME
    ));

    // Exact upper bound p - 2^(2048-64) is excluded; -1 is included.
    let high = p.wrapping_sub(&safety);
    let high_bytes: [u8; 256] = high.to_be_bytes().into();
    assert!(!check_g_in_safety_range(&high_bytes, &TELEGRAM_SAFE_PRIME));

    let just_below_high: [u8; 256] = high.wrapping_sub(&U2048::ONE).to_be_bytes().into();
    assert!(check_g_in_safety_range(
        &just_below_high,
        &TELEGRAM_SAFE_PRIME
    ));
}

#[test]
fn check_group_accepts_only_generators_of_safe_primes() {
    // Not prime
    assert_incorrect_pg(4, 0);
    // Bad prime
    assert_incorrect_pg(13, 0);

    assert_incorrect_pg(11, 2);
    assert_correct_pg(23, 2);

    assert_incorrect_pg(13, 3);
    assert_correct_pg(47, 3);

    assert_correct_pg(11, 4);

    assert_incorrect_pg(13, 5);
    assert_correct_pg(11, 5);
    assert_correct_pg(179, 5);

    assert_incorrect_pg(13, 6);
    assert_correct_pg(383, 6);

    assert_incorrect_pg(13, 7);
    assert_correct_pg(479, 7);
    assert_correct_pg(383, 7);
    assert_correct_pg(503, 7);
}

fn assert_incorrect_pg(p: u32, g: i32) {
    assert!(!check_group(&U2048::from_u32(p), g))
}

fn assert_correct_pg(p: u32, g: i32) {
    assert!(check_group(&U2048::from_u32(p), g))
}
