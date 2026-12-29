// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in sponsored messages, which Telegram asks applications to show.

#![cfg(feature = "sponsored")]

use std::fmt;
use std::time::Duration;

use grammers_mtsender::InvocationError;
use grammers_session::types::PeerRef;
use grammers_tl_types as tl;

use super::Client;
use crate::media::{Media, Photo};
use crate::peer::PeerMap;

#[cfg(test)]
mod tests;

/// Where to show some sponsored messages, and which ones.
///
/// They should be kept for 5 minutes instead of asking for them again.
#[derive(Clone, Debug, Default)]
pub struct SponsoredMessages {
    pub messages: Vec<SponsoredMessage>,
    /// How many messages there have to be between them. Without it, only the first one is shown,
    /// after the last message.
    pub posts_between: Option<usize>,
    /// How many messages there have to be before the first one, in the feed.
    pub first_after_posts: Option<usize>,
    /// When to show the first one, in a video.
    pub start_delay: Option<Duration>,
    /// How long to wait before showing the next one, in a video.
    pub between_delay: Option<Duration>,
}

/// An advertisement, in a channel, a chat with a bot, a video or the feed.
#[derive(Clone)]
pub struct SponsoredMessage {
    pub raw: tl::types::SponsoredMessage,
    peers: PeerMap,
}

impl fmt::Debug for SponsoredMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.raw.fmt(f)
    }
}

impl SponsoredMessage {
    /// Who or what it's about.
    pub fn title(&self) -> &str {
        &self.raw.title
    }

    pub fn text(&self) -> &str {
        &self.raw.message
    }

    /// The format of the text.
    pub fn fmt_entities(&self) -> &[tl::enums::MessageEntity] {
        self.raw.entities.as_deref().unwrap_or_default()
    }

    /// What to open when it's clicked, after [`Client::click_sponsored_message`].
    pub fn url(&self) -> &str {
        &self.raw.url
    }

    pub fn button_text(&self) -> &str {
        &self.raw.button_text
    }

    /// A small photo of who sponsors it.
    pub fn photo(&self) -> Option<Photo> {
        match &self.raw.photo {
            Some(photo @ tl::enums::Photo::Photo(_)) => Some(Photo::from_raw(photo.clone())),
            _ => None,
        }
    }

    /// The photo or video that it has.
    pub fn media(&self) -> Option<Media> {
        Media::from_raw(self.raw.media.clone()?)
    }

    /// Whether to call it "recommended" instead of "sponsored".
    pub fn is_recommended(&self) -> bool {
        self.raw.recommended
    }

    /// Whether [`Client::report_sponsored_message`] can be used.
    pub fn can_report(&self) -> bool {
        self.raw.can_report
    }

    /// Who sponsors it, which has to be shown when someone asks for it.
    pub fn sponsor_info(&self) -> Option<&str> {
        self.raw.sponsor_info.as_deref()
    }

    /// More about who sponsors it, which has to be shown too.
    pub fn additional_info(&self) -> Option<&str> {
        self.raw.additional_info.as_deref()
    }

    /// After how long it can be closed, and when to hide it, in a video.
    pub fn display_duration(&self) -> Option<(Duration, Duration)> {
        let min = seconds(self.raw.min_display_duration?);
        let max = seconds(self.raw.max_display_duration?);
        Some((min, max.max(min)))
    }

    /// The users, groups and channels that are mentioned.
    pub fn peers(&self) -> &PeerMap {
        &self.peers
    }
}

/// How someone clicks a sponsored message.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SponsoredClick {
    /// The button, the title or a link.
    #[default]
    Link,
    /// Its photo or video.
    Media,
    /// The button or a link, while the video fills the screen.
    Fullscreen,
}

/// What happens when a sponsored message is reported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SponsoredReport {
    /// It was reported, so it has to be hidden.
    Reported,
    /// There are no more advertisements for you, so all of them have to be hidden.
    AdsHidden,
    /// One of these has to be chosen, to report it again with its [`SponsoredReportOption::id`].
    ChooseOption {
        title: String,
        options: Vec<SponsoredReportOption>,
    },
    /// Hiding them is only possible with Telegram Premium.
    PremiumRequired,
    /// It's too old.
    Expired,
}

/// Why a sponsored message is reported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SponsoredReportOption {
    pub text: String,
    pub id: Vec<u8>,
}

impl Client {
    /// Fetches the sponsored messages of a channel, or of the chat with a bot.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn f(channel: grammers_session::types::PeerRef, client: grammers_client::Client) -> Result<(), Box<dyn std::error::Error>> {
    /// use grammers_client::client::SponsoredClick;
    ///
    /// let sponsored = client.sponsored_messages(channel).await?;
    /// if let Some(message) = sponsored.messages.first() {
    ///     println!("{}\n{}", message.title(), message.text());
    ///     client.view_sponsored_message(message).await?;
    ///     // When the button is used:
    ///     client.click_sponsored_message(message, SponsoredClick::Link).await?;
    ///     println!("Opening {}", message.url());
    /// }
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn sponsored_messages<C: Into<PeerRef>>(
        &self,
        chat: C,
    ) -> Result<SponsoredMessages, InvocationError> {
        self.get_sponsored(&tl::functions::messages::GetSponsoredMessages {
            peer: chat.into().into(),
            msg_id: None,
        })
        .await
    }

    /// Fetches the advertisements to show while the video of a message is played.
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn sponsored_messages_in_video<C: Into<PeerRef>>(
        &self,
        chat: C,
        message_id: i32,
    ) -> Result<SponsoredMessages, InvocationError> {
        self.get_sponsored(&tl::functions::messages::GetSponsoredMessages {
            peer: chat.into().into(),
            msg_id: Some(message_id),
        })
        .await
    }

    /// Fetches the sponsored messages of the feed, or of what it recommends to you.
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn sponsored_messages_in_feed(
        &self,
        recommendations: bool,
    ) -> Result<SponsoredMessages, InvocationError> {
        self.get_sponsored(&tl::functions::feed::GetSponsoredMessages {
            for_you: recommendations,
        })
        .await
    }

    async fn get_sponsored<R>(&self, request: &R) -> Result<SponsoredMessages, InvocationError>
    where
        R: tl::RemoteCall<Return = tl::enums::messages::SponsoredMessages>,
    {
        let found = match self.invoke(request).await? {
            tl::enums::messages::SponsoredMessages::Empty => {
                return Ok(SponsoredMessages::default());
            }
            tl::enums::messages::SponsoredMessages::Messages(found) => found,
        };
        let peers = self.build_peer_map(found.users, found.chats).await;
        Ok(SponsoredMessages {
            messages: found
                .messages
                .into_iter()
                .map(
                    |tl::enums::SponsoredMessage::Message(raw)| SponsoredMessage {
                        raw,
                        peers: peers.handle(),
                    },
                )
                .collect(),
            posts_between: found
                .posts_between
                .filter(|&posts| posts > 0)
                .map(|posts| posts as usize),
            first_after_posts: found.first_after_posts.map(|posts| posts.max(0) as usize),
            start_delay: found.start_delay.map(seconds),
            between_delay: found.between_delay.map(seconds),
        })
    }

    /// Tells that a sponsored message was seen, once its whole text is on the screen.
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn view_sponsored_message(
        &self,
        message: &SponsoredMessage,
    ) -> Result<(), InvocationError> {
        let random_id = message.raw.random_id.clone();
        self.invoke(&tl::functions::messages::ViewSponsoredMessage { random_id })
            .await
            .map(drop)
    }

    /// Tells that a sponsored message was clicked, before opening [`SponsoredMessage::url`].
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn click_sponsored_message(
        &self,
        message: &SponsoredMessage,
        click: SponsoredClick,
    ) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::messages::ClickSponsoredMessage {
            media: click == SponsoredClick::Media,
            fullscreen: click == SponsoredClick::Fullscreen,
            random_id: message.raw.random_id.clone(),
        })
        .await
        .map(drop)
    }

    /// Reports a sponsored message, or hides all of them.
    ///
    /// Without an option, Telegram answers with the first ones that can be chosen.
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn report_sponsored_message(
        &self,
        message: &SponsoredMessage,
        option: Option<&SponsoredReportOption>,
    ) -> Result<SponsoredReport, InvocationError> {
        use tl::enums::channels::SponsoredMessageReportResult as Report;

        let request = tl::functions::messages::ReportSponsoredMessage {
            random_id: message.raw.random_id.clone(),
            option: option.map(|option| option.id.clone()).unwrap_or_default(),
        };
        match self.invoke(&request).await {
            Ok(Report::Reported) => Ok(SponsoredReport::Reported),
            Ok(Report::AdsHidden) => Ok(SponsoredReport::AdsHidden),
            Ok(Report::ChooseOption(choose)) => Ok(SponsoredReport::ChooseOption {
                title: choose.title,
                options: choose
                    .options
                    .into_iter()
                    .map(|tl::enums::SponsoredMessageReportOption::Option(option)| {
                        SponsoredReportOption {
                            text: option.text,
                            id: option.option,
                        }
                    })
                    .collect(),
            }),
            Err(error) if error.is("AD_EXPIRED") => Ok(SponsoredReport::Expired),
            Err(error) if error.is("PREMIUM_ACCOUNT_REQUIRED") => {
                Ok(SponsoredReport::PremiumRequired)
            }
            Err(error) => Err(error),
        }
    }

    /// Changes whether you see sponsored messages, which needs Telegram Premium.
    ///
    /// # Errors
    ///
    /// If the request fails, for example because you don't have Telegram Premium.
    pub async fn show_sponsored_messages(&self, show: bool) -> Result<(), InvocationError> {
        self.invoke(&tl::functions::account::ToggleSponsoredMessages { enabled: show })
            .await
            .map(drop)
    }
}

/// Times from Telegram should never be negative.
fn seconds(seconds: i32) -> Duration {
    Duration::from_secs(seconds.max(0) as u64)
}
