use super::*;

#[test]
fn ige_round_trip_various_sizes() {
    let key = std::array::from_fn(|i| (i as u8).wrapping_mul(7).wrapping_add(3));
    let iv = std::array::from_fn(|i| (i as u8).wrapping_mul(13).wrapping_add(5));

    for size in [0usize, 16, 64, 1024, 65536] {
        let original: Vec<u8> = (0..size).map(|i| ((i * 31 + 17) & 0xff) as u8).collect();
        let mut buf = original.clone();

        ige_encrypt(&mut buf, &key, &iv);
        if size > 0 {
            assert_ne!(buf, original, "ciphertext must differ from plaintext");
        }

        ige_decrypt(&mut buf, &key, &iv);
        assert_eq!(buf, original, "round-trip failed for size {size}");
    }
}

#[test]
fn ige_bit_flip_propagates_forward() {
    let key = std::array::from_fn(|i| i as u8);
    let iv = std::array::from_fn(|i| 0xff - i as u8);

    let original = vec![0x42u8; 64];
    let mut encrypted = original.clone();
    ige_encrypt(&mut encrypted, &key, &iv);

    // Flip one bit in the first ciphertext block.
    encrypted[0] ^= 0x01;
    ige_decrypt(&mut encrypted, &key, &iv);

    // Infinite Garble Extension propagates the corruption to every subsequent block.
    for (idx, chunk) in encrypted.as_chunks::<16>().0.iter().enumerate() {
        assert_ne!(
            chunk.as_slice(),
            &original[idx * 16..(idx + 1) * 16],
            "block {idx} unexpectedly unaffected by earlier ciphertext bit flip"
        );
    }
}

#[test]
#[should_panic]
fn ige_encrypt_rejects_unaligned_length() {
    let key = [1u8; 32];
    let iv = [2u8; 32];
    let mut buf = [0u8; 15];
    ige_encrypt(&mut buf, &key, &iv);
}

#[test]
#[should_panic]
fn ige_decrypt_rejects_unaligned_length() {
    let key = [1u8; 32];
    let iv = [2u8; 32];
    let mut buf = [0u8; 17];
    ige_decrypt(&mut buf, &key, &iv);
}

#[test]
#[ignore = "manual release throughput benchmark: run with cargo test --release -- --ignored --nocapture"]
fn bench_ige_throughput_512k() {
    use std::time::Instant;

    let key = std::array::from_fn(|i| (i as u8).wrapping_mul(11));
    let iv = std::array::from_fn(|i| (i as u8).wrapping_mul(17));
    let mut buf = vec![0x5au8; 512 * 1024];
    let iters = 32;

    let start = Instant::now();
    for _ in 0..iters {
        ige_encrypt(&mut buf, &key, &iv);
        ige_decrypt(&mut buf, &key, &iv);
    }
    let elapsed = start.elapsed();
    let total_mb = (buf.len() * iters * 2) as f64 / (1024.0 * 1024.0);
    let mib_per_sec = total_mb / elapsed.as_secs_f64();
    assert!(buf.iter().all(|&b| b == 0x5a));
    eprintln!("AES-256-IGE 512 KiB round-trip: {mib_per_sec:.1} MiB/s ({elapsed:?})");
}
