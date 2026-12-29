use grammers_tl_types::{Deserializable, Identifiable, Serializable};

use super::*;
use crate::test_server::{self, Answer, OTHER_DC};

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

#[cfg(feature = "transfers")]
#[test]
fn file_reference_error_classifier_matches_all_variants() {
    assert!(is_file_reference_error("FILE_REFERENCE_EXPIRED"));
    assert!(is_file_reference_error("FILE_REFERENCE_INVALID"));
    assert!(is_file_reference_error("FILEREF_UPGRADE_NEEDED"));
    assert!(!is_file_reference_error("FLOOD_WAIT"));
}

#[cfg(feature = "transfers")]
#[tokio::test]
async fn download_iter_supports_byte_ranges_progress_cancel_and_max_bytes() {
    use std::sync::Mutex;

    use grammers_mtsender::SenderPool;
    use grammers_session::storages::MemorySession;

    struct InMemoryBlob(Vec<u8>);
    impl Downloadable for InMemoryBlob {
        fn to_raw_input_location(&self) -> Option<tl::enums::InputFileLocation> {
            None
        }
        fn to_data(&self) -> Option<Vec<u8>> {
            Some(self.0.clone())
        }
        fn size(&self) -> Option<usize> {
            Some(self.0.len())
        }
    }

    let pool = SenderPool::new(Arc::new(MemorySession::default()), 1);
    let client = Client::new(pool.handle);
    let payload = InMemoryBlob((0u8..100).collect());

    // 1. Byte range slicing + progress callback.
    let progress = Arc::new(Mutex::new(Vec::new()));
    let progress_cb = progress.clone();
    let mut iter = client
        .iter_download(&payload)
        .byte_range(10, 35)
        .unwrap()
        .on_progress(move |p| progress_cb.lock().unwrap().push(p));
    let chunk = iter.next().await.unwrap().unwrap();
    assert_eq!(chunk, (10u8..35).collect::<Vec<_>>());
    assert!(iter.next().await.unwrap().is_none());
    assert_eq!(
        *progress.lock().unwrap(),
        vec![TransferProgress {
            transferred_bytes: 25,
            total_bytes: Some(25),
        }]
    );

    // 2. Invalid/unaligned offset fails without panicking.
    assert!(client.iter_download(&payload).from_offset(-1).is_err());
    assert!(client.iter_download(&payload).from_offset(123).is_err());
    assert!(client.iter_download(&payload).byte_range(20, 10).is_err());

    // 3. Cancellation returns Interrupted immediately.
    let cancel = TransferCancel::new();
    cancel.cancel();
    let mut cancelled_iter = client.iter_download(&payload).cancel_token(cancel.clone());
    match cancelled_iter.next().await.unwrap_err() {
        InvocationError::Io(e) => assert_eq!(e.kind(), io::ErrorKind::Interrupted),
        other => panic!("expected Interrupted, got {other:?}"),
    }

    // 4. max_bytes guardrail rejects oversized downloads & uploads.
    let mut capped = client.iter_download(&payload).max_bytes(50);
    match capped.next().await.unwrap_err() {
        InvocationError::Io(e) => assert_eq!(e.kind(), io::ErrorKind::InvalidData),
        other => panic!("expected InvalidData, got {other:?}"),
    }

    let mut cursor = std::io::Cursor::new(vec![0u8; 200]);
    let upload_err = client
        .upload_stream_with_options(
            &mut cursor,
            200,
            "big.bin".into(),
            UploadOptions {
                max_bytes: Some(100),
                ..UploadOptions::default()
            },
        )
        .await
        .unwrap_err();
    assert_eq!(upload_err.kind(), io::ErrorKind::InvalidInput);

    let cancel_err = client
        .upload_stream_with_options(
            &mut cursor,
            200,
            "cancelled.bin".into(),
            UploadOptions {
                cancel: Some(cancel),
                ..UploadOptions::default()
            },
        )
        .await
        .unwrap_err();
    assert_eq!(cancel_err.kind(), io::ErrorKind::Interrupted);
}

#[derive(Default)]
struct TestFile {
    size: Option<usize>,
    dc_id: Option<i32>,
}

impl Downloadable for TestFile {
    fn to_raw_input_location(&self) -> Option<tl::enums::InputFileLocation> {
        Some(
            tl::types::InputDocumentFileLocation {
                id: 1,
                access_hash: 2,
                file_reference: vec![],
                thumb_size: String::new(),
            }
            .into(),
        )
    }

    fn size(&self) -> Option<usize> {
        self.size
    }

    fn dc_id(&self) -> Option<i32> {
        self.dc_id
    }
}

/// Every four bytes of the file are different.
fn file_contents(size: usize) -> Vec<u8> {
    (0..size as u32 / 4).flat_map(u32::to_le_bytes).collect()
}

/// Answers a request to get a part of a file, with the same limits as Telegram.
fn file_part(contents: &[u8], request: &[u8]) -> Answer {
    let request = tl::functions::upload::GetFile::from_boxed_bytes(request).unwrap();
    let (offset, limit) = (request.offset, i64::from(request.limit));
    let (unit, max) = if request.precise {
        (1024, 1024 * 1024)
    } else {
        (4096, 512 * 1024)
    };
    if offset % unit != 0 {
        return Err((400, "OFFSET_INVALID"));
    }
    if limit % unit != 0
        || !(1..=max).contains(&limit)
        || (!request.precise && (1024 * 1024) % limit != 0)
        || offset / (1024 * 1024) != (offset + limit - 1) / (1024 * 1024)
    {
        return Err((400, "LIMIT_INVALID"));
    }
    let start = (request.offset as usize).min(contents.len());
    let end = (start + request.limit as usize).min(contents.len());
    let file: tl::enums::upload::File = tl::types::upload::File {
        r#type: tl::enums::storage::FileType::FileUnknown,
        mtime: 0,
        bytes: contents[start..end].to_vec(),
    }
    .into();
    Ok(file.to_bytes())
}

#[tokio::test]
async fn download_continues_after_an_error() {
    let contents = file_contents(MAX_CHUNK_SIZE as usize * 2 + 1000);
    let file = contents.clone();
    let mut requests = 0;
    let client = test_server::client(move |_, request| {
        requests += 1;
        if requests == 2 {
            return Err((500, "TIMEOUT"));
        }
        file_part(&file, request)
    })
    .await;

    let mut download = client.iter_download(&TestFile {
        size: Some(contents.len()),
        ..Default::default()
    });
    let mut downloaded = Vec::new();
    let mut errors = 0;
    loop {
        match download.next().await {
            Ok(Some(chunk)) => downloaded.extend(chunk),
            Ok(None) => break,
            Err(_) => errors += 1,
        }
    }

    assert_eq!(errors, 1);
    assert!(downloaded == contents, "got {} bytes", downloaded.len());
}

/// The names of the requests which were made, along with their datacenter.
type Requests = Arc<std::sync::Mutex<Vec<(i32, &'static str)>>>;

/// A client that can only download from the other datacenter, where it has to sign in first.
async fn client_of_other_dc(contents: Vec<u8>, signs_in: bool) -> (Client, Requests) {
    let requests = Requests::default();
    let log = Arc::clone(&requests);
    let mut signed_in = false;
    let client = test_server::client(move |dc_id, request| {
        let (name, answer) = match u32::from_bytes(request).unwrap() {
            tl::functions::auth::ExportAuthorization::CONSTRUCTOR_ID => {
                let auth: tl::enums::auth::ExportedAuthorization =
                    tl::types::auth::ExportedAuthorization {
                        id: 1,
                        bytes: vec![],
                    }
                    .into();
                ("export", Ok(auth.to_bytes()))
            }
            tl::functions::auth::ImportAuthorization::CONSTRUCTOR_ID => {
                signed_in = signs_in;
                let auth: tl::enums::auth::Authorization =
                    tl::types::auth::AuthorizationSignUpRequired {
                        terms_of_service: None,
                    }
                    .into();
                ("import", Ok(auth.to_bytes()))
            }
            _ if dc_id != OTHER_DC => ("get", Err((303, "FILE_MIGRATE_4"))),
            _ if !signed_in => ("get", Err((401, "AUTH_KEY_UNREGISTERED"))),
            _ => ("get", file_part(&contents, request)),
        };
        log.lock().unwrap().push((dc_id, name));
        answer
    })
    .await;
    (client, requests)
}

#[tokio::test]
async fn download_signs_in_to_the_datacenter_of_the_file() {
    let contents = file_contents(MAX_CHUNK_SIZE as usize + 1000);
    let (client, requests) = client_of_other_dc(contents.clone(), true).await;

    let mut download = client.iter_download(&TestFile::default());
    let mut downloaded = Vec::new();
    while let Some(chunk) = download.next().await.unwrap() {
        downloaded.extend(chunk);
    }

    assert!(downloaded == contents, "got {} bytes", downloaded.len());
    assert_eq!(
        *requests.lock().unwrap(),
        [
            (test_server::HOME_DC, "get"),
            (OTHER_DC, "get"),
            (test_server::HOME_DC, "export"),
            (OTHER_DC, "import"),
            (OTHER_DC, "get"),
            (OTHER_DC, "get"), // the second chunk is asked to the right one from the start
        ]
    );
}

#[tokio::test]
async fn download_fails_if_the_account_is_not_authorized() {
    // In the home datacenter, there's nowhere to get the authorization from.
    let client = test_server::client(|_, _| Err((401, "AUTH_KEY_UNREGISTERED"))).await;
    let result = client.iter_download(&TestFile::default()).next().await;
    assert!(result.unwrap_err().is("AUTH_KEY_UNREGISTERED"));

    // In others, getting it may not help.
    let (client, requests) = client_of_other_dc(vec![], false).await;
    let file = TestFile {
        dc_id: Some(OTHER_DC),
        ..Default::default()
    };
    let result = client.iter_download(&file).next().await;
    assert!(result.unwrap_err().is("AUTH_KEY_UNREGISTERED"));
    let requests = requests.lock().unwrap();
    assert_eq!(
        requests.iter().filter(|(_, name)| *name == "get").count(),
        3
    );
}

#[tokio::test]
async fn download_chunks_of_any_size_are_accepted() {
    let contents = file_contents(MAX_CHUNK_SIZE as usize * 4 + 1000);
    let file = contents.clone();
    let client = test_server::client(move |_, request| file_part(&file, request)).await;

    for chunk_size in [512, 256, 300, 132].map(|kib| kib * 1024) {
        let mut download = client
            .iter_download(&TestFile::default())
            .chunk_size(chunk_size)
            .skip_chunks(1);
        let mut downloaded = Vec::new();
        while let Some(chunk) = download.next().await.unwrap() {
            assert!(chunk.len() <= chunk_size as usize);
            downloaded.extend(chunk);
        }
        assert!(
            downloaded == contents[chunk_size as usize..],
            "got {} bytes in chunks of {chunk_size}",
            downloaded.len()
        );
    }
}

#[cfg(feature = "transfers")]
#[tokio::test]
async fn download_ranges_only_request_what_they_need() {
    let contents = file_contents(MAX_CHUNK_SIZE as usize * 4 + 1000);
    let file = contents.clone();
    let requested = Arc::new(AtomicU64::new(0));
    let counter = Arc::clone(&requested);
    let client = test_server::client(move |_, request| {
        let answer = file_part(&file, request);
        if let Ok(answer) = &answer {
            counter.fetch_add(answer.len() as u64, Ordering::Relaxed);
        }
        answer
    })
    .await;
    let download = |range: std::ops::Range<usize>| {
        client
            .iter_download(&TestFile::default())
            .byte_range(range.start as i64, range.end as i64)
            .unwrap()
    };

    for range in [
        5000..5010,
        4096..8192,
        // More than a block, without starting at one.
        4097..contents.len() - 1,
        // Past the end of the file.
        contents.len() - 10..contents.len(),
    ] {
        let mut download = download(range.clone());
        let mut downloaded = Vec::new();
        requested.store(0, Ordering::Relaxed);
        while let Some(chunk) = download.next().await.unwrap() {
            downloaded.extend(chunk);
        }
        assert!(downloaded == contents[range.clone()], "wrong {range:?}");
        let requested = requested.load(Ordering::Relaxed) as usize;
        assert!(
            requested < range.len() + 2 * MIN_CHUNK_SIZE as usize,
            "requested {requested} bytes for {range:?}"
        );
    }

    let mut download = client
        .iter_download(&TestFile::default())
        .from_offset(4096)
        .unwrap();
    let mut downloaded = Vec::new();
    while let Some(chunk) = download.next().await.unwrap() {
        downloaded.extend(chunk);
    }
    assert!(downloaded == contents[4096..]);
}

/// A file which does not exist yet, and is deleted at the end of the test.
#[cfg(feature = "fs")]
struct TempPath(std::path::PathBuf);

#[cfg(feature = "fs")]
impl TempPath {
    fn new(name: &str) -> Self {
        Self(std::env::temp_dir().join(format!("grammers-client-{name}-{}", std::process::id())))
    }
}

#[cfg(feature = "fs")]
impl Drop for TempPath {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(feature = "fs")]
#[tokio::test]
async fn download_media_writes_the_entire_file() {
    // Large enough to be downloaded concurrently, or not.
    for size in [BIG_FILE_SIZE + 1000, 1000] {
        let contents = file_contents(size);
        let file = contents.clone();
        let client = test_server::client(move |_, request| file_part(&file, request)).await;
        let path = TempPath::new(&format!("download-{size}"));

        let file = TestFile {
            size: Some(size),
            ..Default::default()
        };
        client.download_media(&file, &path.0).await.unwrap();

        assert!(std::fs::read(&path.0).unwrap() == contents);
    }
}

#[cfg(feature = "fs")]
#[tokio::test]
async fn download_media_fails_if_the_file_is_incomplete() {
    let contents = file_contents(BIG_FILE_SIZE);
    let client = test_server::client(move |_, request| file_part(&contents, request)).await;
    let path = TempPath::new("download-incomplete");

    let file = TestFile {
        size: Some(BIG_FILE_SIZE + 1000),
        ..Default::default()
    };
    let result = client.download_media(&file, &path.0).await;

    let Err(InvocationError::Io(err)) = result else {
        panic!("unexpected result: {result:?}");
    };
    assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
}

#[cfg(all(feature = "fs", feature = "transfers"))]
#[tokio::test]
async fn download_resumable_ignores_other_files() {
    let contents = file_contents(20_000);
    let file = contents.clone();
    let client = test_server::client(move |_, request| file_part(&file, request)).await;
    let path = TempPath::new("download-resumable");
    let part_path = TempPath(path.0.with_added_extension("part"));

    for (previous, expected) in [
        (contents[..10_000].to_vec(), &contents),
        (vec![0; contents.len() + 5000], &contents),
    ] {
        std::fs::write(&part_path.0, previous).unwrap();
        let file = TestFile {
            size: Some(contents.len()),
            ..Default::default()
        };
        client
            .download_resumable(&file, &path.0, None, None, None)
            .await
            .unwrap();
        assert!(std::fs::read(&path.0).unwrap() == *expected);
        assert!(!part_path.0.exists());
    }
}

/// A client that remembers the contents of the parts it uploads, in order.
async fn uploading_client() -> (Client, Arc<std::sync::Mutex<Vec<Vec<u8>>>>) {
    let parts = Arc::new(std::sync::Mutex::new(Vec::new()));
    let uploaded = Arc::clone(&parts);
    let client = test_server::client(move |_, request| {
        let request = tl::functions::upload::SaveFilePart::from_boxed_bytes(request).unwrap();
        let mut uploaded = uploaded.lock().unwrap();
        assert_eq!(request.file_part as usize, uploaded.len());
        uploaded.push(request.bytes);
        Ok(true.to_bytes())
    })
    .await;
    (client, parts)
}

#[tokio::test]
async fn upload_stream_reads_exactly_its_size() {
    let (client, parts) = uploading_client().await;
    let size = MAX_CHUNK_SIZE as usize + 1000;
    let contents = file_contents(size + 500);

    let mut stream = contents.as_slice();
    client
        .upload_stream(&mut stream, size, "name".to_owned())
        .await
        .unwrap();

    assert!(parts.lock().unwrap().concat() == contents[..size]);
    assert_eq!(stream.len(), 500);
}

#[tokio::test]
async fn upload_stream_fails_with_wrong_sizes() {
    let (client, _) = uploading_client().await;
    for (size, error) in [
        (0, io::ErrorKind::InvalidInput),
        (1001, io::ErrorKind::UnexpectedEof),
    ] {
        let result = client
            .upload_stream(&mut [0; 1000].as_slice(), size, "name".to_owned())
            .await;
        assert_eq!(result.unwrap_err().kind(), error, "for {size}");
    }
}

#[cfg(feature = "fs")]
#[tokio::test]
async fn upload_file_fails_without_a_name() {
    let (client, _) = uploading_client().await;
    assert!(client.upload_file("..").await.is_err());
}
