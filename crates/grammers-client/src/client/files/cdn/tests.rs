use std::sync::{Arc, Mutex};

use grammers_crypto::cdn::decrypt_cdn_chunk;
use grammers_tl_types::{Deserializable, Identifiable, Serializable};

use super::*;
use crate::client::files::tests::{TestFile, file_contents, file_part};
use crate::client::files::{DownloadIter, MAX_CHUNK_SIZE};
use crate::test_server::cdn::{AuthKeys, CDN_DC, RSA_KEY};
use crate::test_server::{self, Answer, HOME_DC};

/// A key that the server doesn't have.
const OTHER_RSA_KEY: &str = "\
-----BEGIN RSA PUBLIC KEY-----
MIIBCgKCAQEApesLx2pyWUunpuOy3H5csogYNZV7iWT3OjmbwyS6AchcxZzS5vOs
cX+ln0S/1jCX8Z6mlO/sqN51zZiV75TvzMt49QULglH8L/Yt1Ux+Re8MLwWBGUJL
XTiR/6PbwuOAKbqTWi8pXLhvF9Sn3qPkV52FyjD+BhjLda1Wy6v/zR7kqgztoBkP
nOrBbvyOxX6JAMp7QH4lcWDIMEzi55eKLXmgmFnpIkrVd/I3pzyTRmZCp0jS6CHQ
mP7/MLJs0XcWIZBU8b1osIRaJ+HRVBh3Thsunysuv3tOQWTOkicAzL9dX4fMbrQC
4j/AYxOdDrQXQSv/PYTLkLy6RwfkA7qupwIDAQAB
-----END RSA PUBLIC KEY-----";

const ENCRYPTION_KEY: [u8; 32] = [1; 32];
const ENCRYPTION_IV: [u8; 16] = [2; 16];
/// The size of the parts of a file which have a hash.
const HASHED_SIZE: usize = 128 * 1024;

/// The names of the requests which were made.
type Requests = Arc<Mutex<Vec<&'static str>>>;

fn hashes_from(contents: &[u8], offset: i64) -> Vec<tl::enums::FileHash> {
    contents
        .chunks(HASHED_SIZE)
        .enumerate()
        .skip(offset as usize / HASHED_SIZE)
        .take(2)
        .map(|(i, part)| {
            tl::types::FileHash {
                offset: (i * HASHED_SIZE) as i64,
                limit: part.len() as i32,
                hash: grammers_crypto::sha256_concat(&[part]).to_vec(),
            }
            .into()
        })
        .collect()
}

/// The behaviour of the datacenters.
struct TestCdn {
    contents: Vec<u8>,
    /// The answers to the requests for the keys. The last one is repeated.
    rsa_keys: Vec<&'static str>,
    /// How many requests are accepted for each redirect.
    requests_per_token: usize,
    /// How many bytes the CDN says that the file has.
    size_in_cdn: usize,
    /// Whether the CDN changes the files.
    tampers: bool,
}

impl TestCdn {
    fn new(contents: Vec<u8>) -> Self {
        Self {
            size_in_cdn: contents.len(),
            contents,
            rsa_keys: vec![RSA_KEY],
            requests_per_token: usize::MAX,
            tampers: false,
        }
    }

    async fn start(mut self) -> (Client, Requests, AuthKeys) {
        let requests = Requests::default();
        let log = Arc::clone(&requests);
        let mut uploaded = false;
        let mut token = 0;
        let mut token_requests = 0;
        let (client, auth_keys) = test_server::cdn::client(move |dc_id, request| {
            use tl::functions::{help, upload};

            let contents = &self.contents;
            let (name, answer): (_, Answer) = match u32::from_bytes(request).unwrap() {
                help::GetCdnConfig::CONSTRUCTOR_ID => {
                    let public_key = self.rsa_keys[0].to_owned();
                    if self.rsa_keys.len() > 1 {
                        self.rsa_keys.remove(0);
                    }
                    let key =
                        |dc_id, public_key| tl::types::CdnPublicKey { dc_id, public_key }.into();
                    let config: tl::enums::CdnConfig = tl::types::CdnConfig {
                        public_keys: vec![
                            key(CDN_DC + 1, OTHER_RSA_KEY.to_owned()),
                            key(CDN_DC, "invalid".to_owned()),
                            key(CDN_DC, public_key),
                        ],
                    }
                    .into();
                    ("keys", Ok(config.to_bytes()))
                }
                upload::GetFile::CONSTRUCTOR_ID => {
                    let get_file = upload::GetFile::from_boxed_bytes(request).unwrap();
                    if get_file.cdn_supported {
                        token += 1;
                        token_requests = 0;
                        let redirect: tl::enums::upload::File =
                            tl::types::upload::FileCdnRedirect {
                                dc_id: CDN_DC,
                                file_token: vec![token],
                                encryption_key: ENCRYPTION_KEY.to_vec(),
                                encryption_iv: ENCRYPTION_IV.to_vec(),
                                file_hashes: hashes_from(contents, get_file.offset),
                            }
                            .into();
                        ("redirect", Ok(redirect.to_bytes()))
                    } else {
                        ("file", file_part(contents, request))
                    }
                }
                upload::GetCdnFileHashes::CONSTRUCTOR_ID => {
                    let request = upload::GetCdnFileHashes::from_boxed_bytes(request).unwrap();
                    assert!((1..=token).contains(&request.file_token[0]));
                    let hashes = hashes_from(contents, request.offset);
                    ("hashes", Ok(hashes.to_bytes()))
                }
                upload::ReuploadCdnFile::CONSTRUCTOR_ID => {
                    let request = upload::ReuploadCdnFile::from_boxed_bytes(request).unwrap();
                    assert!((1..=token).contains(&request.file_token[0]));
                    assert_eq!(request.request_token, [4]);
                    uploaded = true;
                    ("upload", Ok(hashes_from(contents, 0).to_bytes()))
                }
                upload::GetCdnFile::CONSTRUCTOR_ID if token_requests == self.requests_per_token => {
                    ("cdn", Err((400, "FILE_TOKEN_INVALID")))
                }
                upload::GetCdnFile::CONSTRUCTOR_ID if !uploaded => {
                    let answer: tl::enums::upload::CdnFile =
                        tl::types::upload::CdnFileReuploadNeeded {
                            request_token: vec![4],
                        }
                        .into();
                    ("cdn", Ok(answer.to_bytes()))
                }
                upload::GetCdnFile::CONSTRUCTOR_ID => {
                    let request = upload::GetCdnFile::from_boxed_bytes(request).unwrap();
                    assert!((1..=token).contains(&request.file_token[0]));
                    token_requests += 1;
                    let mut contents = contents[..self.size_in_cdn].to_vec();
                    if self.tampers {
                        contents[HASHED_SIZE] ^= 1;
                    }
                    ("cdn", cdn_file_part(&contents, &request))
                }
                constructor => panic!("unexpected {}", tl::name_for_id(constructor)),
            };
            let in_cdn = name == "cdn";
            assert_eq!(dc_id, if in_cdn { CDN_DC } else { HOME_DC });
            log.lock().unwrap().push(name);
            answer
        })
        .await;
        (client, requests, auth_keys)
    }
}

/// Answers a request to the CDN, with the limits in <https://core.telegram.org/cdn>.
fn cdn_file_part(contents: &[u8], request: &tl::functions::upload::GetCdnFile) -> Answer {
    const MIB: i64 = 1024 * 1024;

    let (offset, limit) = (request.offset, i64::from(request.limit));
    if offset % 4096 != 0 {
        return Err((400, "OFFSET_INVALID"));
    }
    if limit <= 0
        || limit % 4096 != 0
        || MIB % limit != 0
        || offset / MIB != (offset + limit - 1) / MIB
    {
        return Err((400, "LIMIT_INVALID"));
    }
    let start = (offset as usize).min(contents.len());
    let end = (start + limit as usize).min(contents.len());
    let mut bytes = contents[start..end].to_vec();
    // Encrypting is the same as decrypting.
    decrypt_cdn_chunk(&ENCRYPTION_KEY, &ENCRYPTION_IV, offset, &mut bytes).unwrap();
    let file: tl::enums::upload::CdnFile = tl::types::upload::CdnFile { bytes }.into();
    Ok(file.to_bytes())
}

async fn read_all(mut download: DownloadIter) -> Result<Vec<u8>, InvocationError> {
    let mut downloaded = Vec::new();
    while let Some(chunk) = download.next().await? {
        downloaded.extend(chunk);
    }
    Ok(downloaded)
}

fn iter_download(client: &Client) -> DownloadIter {
    client
        .iter_download(&TestFile::default())
        .cdn_supported(true)
}

async fn download(client: &Client) -> Result<Vec<u8>, InvocationError> {
    read_all(iter_download(client)).await
}

fn count(requests: &Requests, name: &str) -> usize {
    let requests = requests.lock().unwrap();
    requests.iter().filter(|request| **request == name).count()
}

// Its datacenters don't have the usual RSA keys, so connecting to them always failed.
#[tokio::test]
async fn files_are_downloaded_from_the_cdn_with_its_own_keys() {
    let contents = file_contents(MAX_CHUNK_SIZE as usize + 1000);
    let (client, requests, auth_keys) = TestCdn::new(contents.clone()).start().await;

    assert!(download(&client).await.unwrap() == contents);
    assert_eq!(count(&requests, "keys"), 1);
    assert_eq!(auth_keys.len(), 1);

    // The server doesn't keep authorization keys for long.
    auth_keys.clear();
    assert!(download(&client).await.unwrap() == contents);
    assert_eq!(count(&requests, "keys"), 1);
    assert_eq!(auth_keys.len(), 1);

    let session = &client.0.session;
    assert!(session.dc_option(CDN_DC).unwrap().is_none());
}

#[tokio::test]
async fn keys_of_the_cdn_are_loaded_again_if_they_changed() {
    let contents = file_contents(1000);
    let mut cdn = TestCdn::new(contents.clone());
    cdn.rsa_keys = vec![OTHER_RSA_KEY, RSA_KEY];
    let (client, requests, _) = cdn.start().await;
    assert!(download(&client).await.unwrap() == contents);
    assert_eq!(count(&requests, "keys"), 2);
}

#[tokio::test]
async fn files_are_not_downloaded_from_servers_with_unknown_keys() {
    let mut cdn = TestCdn::new(vec![0; 1000]);
    cdn.rsa_keys = vec![OTHER_RSA_KEY];
    let (client, requests, _) = cdn.start().await;
    let result = download(&client).await;
    assert!(
        matches!(result, Err(InvocationError::Authentication(_))),
        "{result:?}"
    );
    assert_eq!(count(&requests, "cdn"), 0);

    let mut cdn = TestCdn::new(vec![0; 1000]);
    cdn.rsa_keys = vec!["no key"];
    let (client, _, _) = cdn.start().await;
    let result = download(&client).await;
    assert!(
        matches!(&result, Err(InvocationError::Io(e)) if e.kind() == io::ErrorKind::NotFound),
        "{result:?}"
    );
}

// Every chunk was first asked to the main datacenter, just to be redirected again.
#[tokio::test]
async fn files_are_redirected_to_the_cdn_only_once() {
    let contents = file_contents(MAX_CHUNK_SIZE as usize * 3 + 1000);
    let (client, requests, _) = TestCdn::new(contents.clone()).start().await;
    assert!(download(&client).await.unwrap() == contents);
    assert_eq!(count(&requests, "redirect"), 1);
    // One for each chunk, and the one that was not in the CDN yet.
    assert_eq!(count(&requests, "cdn"), 5);
}

// The CDN has more restrictions, and nothing can be verified without all that its hash is for.
#[tokio::test]
async fn chunks_of_any_size_are_downloaded_from_the_cdn() {
    let contents = file_contents(MAX_CHUNK_SIZE as usize * 2 + 1000);
    let (client, requests, _) = TestCdn::new(contents.clone()).start().await;
    for chunk_size in [512, 300, 132, 64].map(|kib| kib * 1024) {
        requests.lock().unwrap().clear();
        let download = iter_download(&client).chunk_size(chunk_size).skip_chunks(1);
        assert!(read_all(download).await.unwrap() == contents[chunk_size as usize..]);
        assert!(count(&requests, "cdn") <= contents.len() / HASHED_SIZE + 1);
    }
}

// The error was returned, even though the file can still be downloaded.
#[tokio::test]
async fn files_are_downloaded_after_their_token_expires() {
    let contents = file_contents(MAX_CHUNK_SIZE as usize * 3 + 1000);
    let mut cdn = TestCdn::new(contents.clone());
    cdn.requests_per_token = 2;
    let (client, requests, _) = cdn.start().await;
    assert!(download(&client).await.unwrap() == contents);
    assert_eq!(count(&requests, "redirect"), 2);
    assert_eq!(count(&requests, "file"), 0);

    let mut cdn = TestCdn::new(contents.clone());
    cdn.requests_per_token = 0;
    let (client, requests, _) = cdn.start().await;
    assert!(download(&client).await.unwrap() == contents);
    assert_eq!(count(&requests, "file"), 4);
}

#[tokio::test]
async fn changed_files_of_the_cdn_are_errors() {
    let contents = file_contents(MAX_CHUNK_SIZE as usize);
    let mut cdn = TestCdn::new(contents.clone());
    cdn.tampers = true;
    let (client, _, _) = cdn.start().await;
    let mut download = iter_download(&client).chunk_size(HASHED_SIZE as i32);

    assert!(download.next().await.unwrap().unwrap() == contents[..HASHED_SIZE]);
    let result = download.next().await;
    assert!(
        matches!(&result, Err(InvocationError::Io(e)) if e.kind() == io::ErrorKind::InvalidData),
        "{result:?}"
    );
}

// The CDN isn't trusted, but it could say that a file ends sooner.
#[tokio::test]
async fn incomplete_files_of_the_cdn_are_errors() {
    let contents = file_contents(HASHED_SIZE * 2);
    for size_in_cdn in [0, HASHED_SIZE, HASHED_SIZE + 1000] {
        let mut cdn = TestCdn::new(contents.clone());
        cdn.size_in_cdn = size_in_cdn;
        let (client, _, _) = cdn.start().await;
        let result = download(&client).await;
        assert!(
            matches!(&result, Err(InvocationError::Io(e)) if e.kind() == io::ErrorKind::InvalidData),
            "{:?} with {size_in_cdn}",
            result.map(|downloaded| downloaded.len())
        );
    }

    // Without a hash after the end, only the size tells.
    let contents = file_contents(HASHED_SIZE * 4);
    let mut cdn = TestCdn::new(contents.clone());
    cdn.size_in_cdn = HASHED_SIZE * 2;
    let (client, _, _) = cdn.start().await;
    let file = TestFile {
        size: Some(contents.len()),
        ..Default::default()
    };
    let result = read_all(client.iter_download(&file).cdn_supported(true)).await;
    assert!(
        matches!(&result, Err(InvocationError::Io(e)) if e.kind() == io::ErrorKind::UnexpectedEof),
        "{:?}",
        result.map(|downloaded| downloaded.len())
    );
}

// Only the iterator could use the CDN.
#[cfg(feature = "fs")]
#[tokio::test]
async fn media_is_saved_from_the_cdn_in_simultaneous_parts() {
    use crate::client::files::tests::TempPath;
    use crate::client::files::{BIG_FILE_SIZE, MIN_WORKER_COUNT};

    let path = TempPath::new("cdn");
    for (size, workers) in [(1000, 1), (BIG_FILE_SIZE + 1000, MIN_WORKER_COUNT)] {
        let contents = file_contents(size);
        let (client, requests, _) = TestCdn::new(contents.clone()).start().await;
        let file = TestFile {
            size: Some(size),
            ..Default::default()
        };

        client
            .download_media_with_cdn(&file, &path.0)
            .await
            .unwrap();
        assert!(std::fs::read(&path.0).unwrap() == contents);
        assert_eq!(count(&requests, "redirect"), workers);
        assert_eq!(count(&requests, "file"), 0);
    }

    // It has to be chosen.
    let (client, requests, _) = TestCdn::new(file_contents(1000)).start().await;
    let file = TestFile::default();
    client.download_media(&file, &path.0).await.unwrap();
    assert_eq!(count(&requests, "redirect"), 0);
}
