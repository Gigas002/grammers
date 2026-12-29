use super::*;

#[test]
fn cdn_redirect_returns_unsupported_error_instead_of_panicking() {
    let redirect = tl::enums::upload::File::CdnRedirect(tl::types::upload::FileCdnRedirect {
        dc_id: 203,
        file_token: vec![1, 2, 3],
        encryption_key: vec![0; 32],
        encryption_iv: vec![0; 16],
        file_hashes: vec![],
    });
    let err = extract_file_bytes(redirect).unwrap_err();
    match err {
        InvocationError::Io(io_err) => {
            assert_eq!(io_err.kind(), io::ErrorKind::Unsupported);
        }
        other => panic!("expected Io(Unsupported), got {other:?}"),
    }
}

#[cfg(feature = "cdn")]
#[test]
fn cdn_chunk_decryption_verifies_hashes_and_rejects_tampering() {
    let key = [0x42u8; 32];
    let iv = [0x24u8; 16];
    let plaintext = b"verified telegram cdn chunk payload!123456789012".to_vec();
    let hash = grammers_crypto::sha256_concat(&[&plaintext]).to_vec();

    let mut encrypted = plaintext.clone();
    grammers_crypto::cdn::decrypt_cdn_chunk(&key, &iv, 0, &mut encrypted).unwrap();

    let file_hashes = vec![tl::enums::FileHash::Hash(tl::types::FileHash {
        offset: 0,
        limit: plaintext.len() as i32,
        hash,
    })];
    let redirect = tl::types::upload::FileCdnRedirect {
        dc_id: 203,
        file_token: vec![1, 2, 3],
        encryption_key: key.to_vec(),
        encryption_iv: iv.to_vec(),
        file_hashes: file_hashes.clone(),
    };

    let verified =
        decrypt_and_verify_tl_cdn_chunk(&redirect, 0, encrypted.clone(), &file_hashes).unwrap();
    assert_eq!(verified, plaintext);

    // Tampered byte must fail hard with InvalidData.
    let mut tampered = encrypted;
    tampered[0] ^= 0x80;
    let err = decrypt_and_verify_tl_cdn_chunk(&redirect, 0, tampered, &file_hashes).unwrap_err();
    match err {
        InvocationError::Io(io_err) => assert_eq!(io_err.kind(), io::ErrorKind::InvalidData),
        other => panic!("expected Io(InvalidData), got {other:?}"),
    }
}
