use std::sync::{Arc, Mutex};

use grammers_crypto::cdn::decrypt_cdn_chunk;
use grammers_tl_types::{Deserializable, Identifiable, Serializable};

use super::*;
use crate::client::files::MAX_CHUNK_SIZE;
use crate::client::files::tests::{TestFile, file_contents};
use crate::test_server::cdn::{AuthKeys, CDN_DC, RSA_KEY};
use crate::test_server::{self, Answer, HOME_DC};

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

/// The names of the requests which were made, along with their datacenter.
type Requests = Arc<Mutex<Vec<(i32, &'static str)>>>;

fn hashes_from(contents: &[u8], offset: i64) -> Vec<tl::enums::FileHash> {
    contents
        .chunks(HASHED_SIZE)
        .enumerate()
        .skip(offset as usize / HASHED_SIZE)
        .take(8)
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

/// A client whose files are in the CDN, which has the last of the given keys. The previous ones
/// are the answers to the first requests for them.
async fn client_with_cdn(
    contents: Vec<u8>,
    mut rsa_keys: Vec<&'static str>,
) -> (Client, Requests, AuthKeys) {
    let requests = Requests::default();
    let log = Arc::clone(&requests);
    let mut uploaded = false;
    let (client, auth_keys) = test_server::cdn::client(move |dc_id, request| {
        use tl::functions::{help, upload};

        let (name, answer): (_, Answer) = match u32::from_bytes(request).unwrap() {
            help::GetCdnConfig::CONSTRUCTOR_ID => {
                let public_key = rsa_keys[0].to_owned();
                if rsa_keys.len() > 1 {
                    rsa_keys.remove(0);
                }
                let key = |dc_id, public_key| tl::types::CdnPublicKey { dc_id, public_key }.into();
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
                let request = upload::GetFile::from_boxed_bytes(request).unwrap();
                assert!(request.cdn_supported);
                let redirect: tl::enums::upload::File = tl::types::upload::FileCdnRedirect {
                    dc_id: CDN_DC,
                    file_token: vec![3],
                    encryption_key: ENCRYPTION_KEY.to_vec(),
                    encryption_iv: ENCRYPTION_IV.to_vec(),
                    file_hashes: hashes_from(&contents, request.offset),
                }
                .into();
                ("file", Ok(redirect.to_bytes()))
            }
            upload::GetCdnFileHashes::CONSTRUCTOR_ID => {
                let request = upload::GetCdnFileHashes::from_boxed_bytes(request).unwrap();
                let hashes = hashes_from(&contents, request.offset);
                ("hashes", Ok(hashes.to_bytes()))
            }
            upload::ReuploadCdnFile::CONSTRUCTOR_ID => {
                let request = upload::ReuploadCdnFile::from_boxed_bytes(request).unwrap();
                assert_eq!(request.request_token, [4]);
                uploaded = true;
                ("upload", Ok(hashes_from(&contents, 0).to_bytes()))
            }
            upload::GetCdnFile::CONSTRUCTOR_ID if !uploaded => {
                let answer: tl::enums::upload::CdnFile = tl::types::upload::CdnFileReuploadNeeded {
                    request_token: vec![4],
                }
                .into();
                ("cdn", Ok(answer.to_bytes()))
            }
            upload::GetCdnFile::CONSTRUCTOR_ID => {
                let request = upload::GetCdnFile::from_boxed_bytes(request).unwrap();
                assert_eq!(request.file_token, [3]);
                let start = (request.offset as usize).min(contents.len());
                let end = (start + request.limit as usize).min(contents.len());
                let mut bytes = contents[start..end].to_vec();
                // Encrypting is the same as decrypting.
                decrypt_cdn_chunk(&ENCRYPTION_KEY, &ENCRYPTION_IV, request.offset, &mut bytes)
                    .unwrap();
                let file: tl::enums::upload::CdnFile = tl::types::upload::CdnFile { bytes }.into();
                ("cdn", Ok(file.to_bytes()))
            }
            constructor => panic!("unexpected {}", tl::name_for_id(constructor)),
        };
        let in_cdn = name == "cdn";
        assert_eq!(dc_id, if in_cdn { CDN_DC } else { HOME_DC });
        log.lock().unwrap().push((dc_id, name));
        answer
    })
    .await;
    (client, requests, auth_keys)
}

async fn download(client: &Client) -> Result<Vec<u8>, InvocationError> {
    let mut download = client
        .iter_download(&TestFile::default())
        .cdn_supported(true);
    let mut downloaded = Vec::new();
    while let Some(chunk) = download.next().await? {
        downloaded.extend(chunk);
    }
    Ok(downloaded)
}

fn count(requests: &Requests, name: &str) -> usize {
    let requests = requests.lock().unwrap();
    requests.iter().filter(|request| request.1 == name).count()
}

// Its datacenters don't have the usual RSA keys, so connecting to them always failed.
#[tokio::test]
async fn files_are_downloaded_from_the_cdn_with_its_own_keys() {
    let contents = file_contents(MAX_CHUNK_SIZE as usize + 1000);
    let (client, requests, auth_keys) = client_with_cdn(contents.clone(), vec![RSA_KEY]).await;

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
    let keys = vec![OTHER_RSA_KEY, RSA_KEY];
    let (client, requests, _) = client_with_cdn(contents.clone(), keys).await;
    assert!(download(&client).await.unwrap() == contents);
    assert_eq!(count(&requests, "keys"), 2);
}

#[tokio::test]
async fn files_are_not_downloaded_from_servers_with_unknown_keys() {
    let (client, requests, _) = client_with_cdn(vec![0; 1000], vec![OTHER_RSA_KEY]).await;
    let result = download(&client).await;
    assert!(
        matches!(result, Err(InvocationError::Authentication(_))),
        "{result:?}"
    );
    assert_eq!(count(&requests, "cdn"), 0);

    let (client, _, _) = client_with_cdn(vec![0; 1000], vec!["no key"]).await;
    let result = download(&client).await;
    assert!(
        matches!(&result, Err(InvocationError::Io(e)) if e.kind() == io::ErrorKind::NotFound),
        "{result:?}"
    );
}
