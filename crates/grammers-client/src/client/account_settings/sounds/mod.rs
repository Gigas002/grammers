// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_mtsender::InvocationError;
use grammers_tl_types as tl;

use crate::Client;
use crate::media::{Document, Uploaded};

/// What sounds when a notification is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotificationSound {
    /// The one that the app has by default.
    Default,
    /// None at all.
    Silent,
    /// One that only the app or device that chose it knows.
    Local { title: String, data: String },
    /// The one of [`Client::saved_sounds`] with this [`Document::id`].
    Saved(i64),
}

impl From<tl::enums::NotificationSound> for NotificationSound {
    fn from(raw: tl::enums::NotificationSound) -> Self {
        use tl::enums::NotificationSound as S;
        match raw {
            S::Default => Self::Default,
            S::None => Self::Silent,
            S::Local(sound) => Self::Local {
                title: sound.title,
                data: sound.data,
            },
            S::Ringtone(sound) => Self::Saved(sound.id),
        }
    }
}

impl From<NotificationSound> for tl::enums::NotificationSound {
    fn from(sound: NotificationSound) -> Self {
        match sound {
            NotificationSound::Default => Self::Default,
            NotificationSound::Silent => Self::None,
            NotificationSound::Local { title, data } => {
                tl::types::NotificationSoundLocal { title, data }.into()
            }
            NotificationSound::Saved(id) => tl::types::NotificationSoundRingtone { id }.into(),
        }
    }
}

/// The sound for messages and the one for stories, on the platform where this is running.
///
/// There's one for Android, another for iOS, and another for everything else.
pub(super) fn platform_sounds(
    settings: &mut tl::types::PeerNotifySettings,
) -> [Option<NotificationSound>; 2] {
    let sounds = if cfg!(target_os = "android") {
        [
            &mut settings.android_sound,
            &mut settings.stories_android_sound,
        ]
    } else if cfg!(all(target_vendor = "apple", not(target_os = "macos"))) {
        [&mut settings.ios_sound, &mut settings.stories_ios_sound]
    } else {
        [&mut settings.other_sound, &mut settings.stories_other_sound]
    };
    sounds.map(|sound| sound.take().map(Into::into))
}

impl Client {
    /// The sounds that the account has saved for notifications (`account.getSavedRingtones`).
    ///
    /// They are [`Document`]s, so they can be downloaded, and are chosen with
    /// [`NotificationSound::Saved`].
    pub async fn saved_sounds(&self) -> Result<Vec<Document>, InvocationError> {
        match self
            .invoke(&tl::functions::account::GetSavedRingtones { hash: 0 })
            .await?
        {
            tl::enums::account::SavedRingtones::Ringtones(sounds) => Ok(sounds
                .ringtones
                .into_iter()
                .filter(|sound| matches!(sound, tl::enums::Document::Document(_)))
                .map(sound_from_raw)
                .collect()),
            tl::enums::account::SavedRingtones::NotModified => {
                Err(InvocationError::Dropped(super::super::NOT_MODIFIED_REASON))
            }
        }
    }

    /// Saves a sound for notifications from a file (`account.uploadRingtone`), and returns it.
    ///
    /// Telegram converts it if it isn't an MP3. The configuration of Telegram limits how long and
    /// big sounds can be, and how many there are.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn f(client: grammers_client::Client) -> Result<(), Box<dyn std::error::Error>> {
    /// use grammers_client::client::{NotificationSound, NotifyTarget};
    ///
    /// let file = client.upload_file("ding.mp3").await?;
    /// let sound = client.upload_sound(file).await?;
    ///
    /// let mut settings = client.get_notify_settings(NotifyTarget::Users).await?;
    /// settings.sound = Some(NotificationSound::Saved(sound.id()));
    /// client.update_notify_settings(NotifyTarget::Users, settings).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn upload_sound(&self, file: Uploaded) -> Result<Document, InvocationError> {
        let file_name = file.name().to_string();
        let sound = self
            .invoke(&tl::functions::account::UploadRingtone {
                mime_type: mime_guess::from_path(&file_name)
                    .first_or_octet_stream()
                    .to_string(),
                file: file.raw,
                file_name,
            })
            .await?;
        let sound = sound_from_raw(sound);
        // Telegram says that it has to be saved now, but TDLib expects it to be there already.
        let saved = self.saved_sounds().await?;
        if saved.iter().any(|saved| saved.id() == sound.id()) {
            Ok(sound)
        } else {
            self.save_sound(&sound).await
        }
    }

    /// Saves a voice message or a song as a sound for notifications (`account.saveRingtone`).
    ///
    /// Returns the sound that was saved, which isn't the same if it had to be converted.
    pub async fn save_sound(&self, sound: &Document) -> Result<Document, InvocationError> {
        let saved = self
            .invoke(&tl::functions::account::SaveRingtone {
                id: sound.to_raw_input_document(),
                unsave: false,
            })
            .await?;
        Ok(match saved {
            tl::enums::account::SavedRingtone::Ringtone => sound.clone(),
            tl::enums::account::SavedRingtone::Converted(converted) => {
                sound_from_raw(converted.document)
            }
        })
    }

    /// Removes one of the [`Client::saved_sounds`] (`account.saveRingtone`).
    pub async fn remove_saved_sound(&self, sound: &Document) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::account::SaveRingtone {
            id: sound.to_raw_input_document(),
            unsave: true,
        })
        .await
        .map(drop)
    }
}

fn sound_from_raw(document: tl::enums::Document) -> Document {
    Document::from_raw_media(tl::types::MessageMediaDocument {
        nopremium: false,
        spoiler: false,
        video: false,
        round: false,
        voice: false,
        document: Some(document),
        alt_documents: None,
        video_cover: None,
        video_timestamp: None,
        ttl_seconds: None,
    })
}

#[cfg(test)]
mod tests;
