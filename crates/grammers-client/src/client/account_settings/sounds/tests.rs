use std::sync::{Arc, Mutex};

use grammers_tl_types::{Deserializable, Serializable};

use super::super::{NotifySettings, NotifyTarget};
use super::*;
use crate::test_server;

fn sound(id: i64) -> tl::enums::Document {
    tl::types::Document {
        id,
        access_hash: 0,
        file_reference: vec![],
        date: 0,
        mime_type: "audio/mpeg".to_string(),
        size: 1,
        thumbs: None,
        video_thumbs: None,
        dc_id: 2,
        attributes: vec![],
    }
    .into()
}

#[tokio::test]
async fn settings_that_are_saved_again_do_not_change() {
    let local = tl::types::NotificationSoundLocal {
        title: "a".to_string(),
        data: "b".to_string(),
    };
    for (raw, sound) in [
        (
            tl::enums::NotificationSound::Default,
            NotificationSound::Default,
        ),
        (
            tl::enums::NotificationSound::None,
            NotificationSound::Silent,
        ),
        (
            local.into(),
            NotificationSound::Local {
                title: "a".to_string(),
                data: "b".to_string(),
            },
        ),
        (
            tl::types::NotificationSoundRingtone { id: 7 }.into(),
            NotificationSound::Saved(7),
        ),
    ] {
        let expected = raw.clone();
        let client = test_server::client(move |_, request| {
            if tl::functions::account::GetNotifySettings::from_boxed_bytes(request).is_ok() {
                let settings: tl::enums::PeerNotifySettings = tl::types::PeerNotifySettings {
                    show_previews: Some(true),
                    silent: Some(false),
                    mute_until: Some(5),
                    ios_sound: Some(raw.clone()),
                    android_sound: Some(raw.clone()),
                    other_sound: Some(raw.clone()),
                    stories_muted: Some(true),
                    stories_hide_sender: Some(false),
                    stories_ios_sound: Some(tl::enums::NotificationSound::None),
                    stories_android_sound: Some(tl::enums::NotificationSound::None),
                    stories_other_sound: Some(tl::enums::NotificationSound::None),
                }
                .into();
                return Ok(settings.to_bytes());
            }
            let request =
                tl::functions::account::UpdateNotifySettings::from_boxed_bytes(request).unwrap();
            let settings = tl::types::InputPeerNotifySettings {
                show_previews: Some(true),
                silent: Some(false),
                mute_until: Some(5),
                sound: Some(expected.clone()),
                stories_muted: Some(true),
                stories_hide_sender: Some(false),
                stories_sound: Some(tl::enums::NotificationSound::None),
            };
            assert_eq!(request.settings, settings.into());
            Ok(true.to_bytes())
        })
        .await;

        let target = NotifyTarget::Users;
        let settings = client.get_notify_settings(target).await.unwrap();
        assert_eq!(settings.sound, Some(sound));
        assert_eq!(settings.stories_sound, Some(NotificationSound::Silent));
        assert!(
            client
                .update_notify_settings(target, settings)
                .await
                .unwrap()
        );
    }
    assert_eq!(NotifySettings::default().sound, None);
}

#[tokio::test]
async fn sounds_can_be_saved_and_removed() {
    // The first file that's uploaded is saved with that, and the second one has to be converted.
    let saved = Arc::new(Mutex::new(vec![1]));
    let on_server = Arc::clone(&saved);
    let client = test_server::client(move |_, request| {
        let mut saved = on_server.lock().unwrap();
        if let Ok(request) = tl::functions::account::UploadRingtone::from_boxed_bytes(request) {
            if request.file_name == "a.mp3" {
                assert_eq!(request.mime_type, "audio/mpeg");
                saved.insert(0, 2);
                return Ok(sound(2).to_bytes());
            }
            assert_eq!(request.mime_type, "audio/ogg");
            return Ok(sound(3).to_bytes());
        }
        if let Ok(request) = tl::functions::account::SaveRingtone::from_boxed_bytes(request) {
            let tl::enums::InputDocument::Document(document) = request.id else {
                panic!("no document");
            };
            let result = if request.unsave {
                saved.retain(|&id| id != document.id);
                tl::enums::account::SavedRingtone::Ringtone
            } else {
                assert_eq!(document.id, 3);
                saved.insert(0, 4);
                tl::types::account::SavedRingtoneConverted { document: sound(4) }.into()
            };
            return Ok(result.to_bytes());
        }
        tl::functions::account::GetSavedRingtones::from_boxed_bytes(request).unwrap();
        let mut ringtones: Vec<_> = saved.iter().map(|&id| sound(id)).collect();
        ringtones.push(tl::types::DocumentEmpty { id: 100 }.into());
        let sounds: tl::enums::account::SavedRingtones =
            tl::types::account::SavedRingtones { hash: 1, ringtones }.into();
        Ok(sounds.to_bytes())
    })
    .await;
    let file = |name: &str| {
        Uploaded::from_raw(
            tl::types::InputFile {
                id: 1,
                parts: 1,
                name: name.to_string(),
                md5_checksum: String::new(),
            }
            .into(),
        )
    };

    let first = client.upload_sound(file("a.mp3")).await.unwrap();
    assert_eq!(first.id(), 2);
    let second = client.upload_sound(file("b.ogg")).await.unwrap();
    assert_eq!(second.id(), 4);
    client.remove_saved_sound(&first).await.unwrap();

    let sounds = client.saved_sounds().await.unwrap();
    assert_eq!(sounds.iter().map(Document::id).collect::<Vec<_>>(), [4, 1]);
}
