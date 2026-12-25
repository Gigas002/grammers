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
