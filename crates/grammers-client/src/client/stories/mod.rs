// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in Telegram Stories wrappers (`stories.*`): reading, reacting,
//! publishing, editing, stealth mode, viewer lists, and story albums.

#![cfg(feature = "stories")]

use grammers_mtsender::InvocationError;
use grammers_session::types::{PeerId, PeerRef};
use grammers_tl_types as tl;

use super::Client;
use crate::utils::generate_random_id;

/// Aggregated view and reaction counts for a story (`StoryViews`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoryViewsSummary {
    pub has_viewers: bool,
    pub views_count: i32,
    pub forwards_count: Option<i32>,
    pub reactions_count: Option<i32>,
    pub recent_viewers: Vec<i64>,
}

impl From<tl::enums::StoryViews> for StoryViewsSummary {
    fn from(raw: tl::enums::StoryViews) -> Self {
        match raw {
            tl::enums::StoryViews::Views(v) => Self {
                has_viewers: v.has_viewers,
                views_count: v.views_count,
                forwards_count: v.forwards_count,
                reactions_count: v.reactions_count,
                recent_viewers: v.recent_viewers.unwrap_or_default(),
            },
        }
    }
}

/// Full metadata of a visible story (`StoryItem::Item`).
#[derive(Clone, Debug, PartialEq)]
pub struct StoryDetails {
    pub id: i32,
    pub date: i32,
    pub expire_date: i32,
    pub pinned: bool,
    pub public: bool,
    pub close_friends: bool,
    pub noforwards: bool,
    pub edited: bool,
    pub contacts: bool,
    pub selected_contacts: bool,
    pub outgoing: bool,
    pub from_id: Option<PeerId>,
    pub caption: Option<String>,
    pub entities: Vec<tl::enums::MessageEntity>,
    pub media: tl::enums::MessageMedia,
    pub views: Option<StoryViewsSummary>,
    pub sent_reaction: Option<tl::enums::Reaction>,
    pub albums: Vec<i32>,
}

/// A decoded story item (`StoryItem`).
#[derive(Clone, Debug, PartialEq)]
pub enum StoryEntry {
    Deleted {
        id: i32,
    },
    Skipped {
        id: i32,
        date: i32,
        expire_date: i32,
        close_friends: bool,
        live: bool,
    },
    Item(Box<StoryDetails>),
}

impl StoryEntry {
    /// Return the story ID across all variants.
    pub fn id(&self) -> i32 {
        match self {
            Self::Deleted { id } | Self::Skipped { id, .. } => *id,
            Self::Item(item) => item.id,
        }
    }
}

impl From<tl::enums::StoryItem> for StoryEntry {
    fn from(raw: tl::enums::StoryItem) -> Self {
        match raw {
            tl::enums::StoryItem::Deleted(d) => Self::Deleted { id: d.id },
            tl::enums::StoryItem::Skipped(s) => Self::Skipped {
                id: s.id,
                date: s.date,
                expire_date: s.expire_date,
                close_friends: s.close_friends,
                live: s.live,
            },
            tl::enums::StoryItem::Item(i) => Self::Item(Box::new(StoryDetails {
                id: i.id,
                date: i.date,
                expire_date: i.expire_date,
                pinned: i.pinned,
                public: i.public,
                close_friends: i.close_friends,
                noforwards: i.noforwards,
                edited: i.edited,
                contacts: i.contacts,
                selected_contacts: i.selected_contacts,
                outgoing: i.out,
                from_id: i.from_id.map(Into::into),
                caption: i.caption,
                entities: i.entities.unwrap_or_default(),
                media: i.media,
                views: i.views.map(Into::into),
                sent_reaction: i.sent_reaction,
                albums: i.albums.unwrap_or_default(),
            })),
        }
    }
}

/// Active stories belonging to a single peer (`PeerStories`).
#[derive(Clone, Debug, PartialEq)]
pub struct PeerStoriesFeed {
    pub peer_id: PeerId,
    pub max_read_id: Option<i32>,
    pub stories: Vec<StoryEntry>,
}

impl From<tl::enums::PeerStories> for PeerStoriesFeed {
    fn from(raw: tl::enums::PeerStories) -> Self {
        match raw {
            tl::enums::PeerStories::Stories(s) => Self {
                peer_id: s.peer.into(),
                max_read_id: s.max_read_id,
                stories: s.stories.into_iter().map(Into::into).collect(),
            },
        }
    }
}

/// Stealth mode timers (`StoriesStealthMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoriesStealthModeInfo {
    pub active_until_date: Option<i32>,
    pub cooldown_until_date: Option<i32>,
}

impl From<tl::enums::StoriesStealthMode> for StoriesStealthModeInfo {
    fn from(raw: tl::enums::StoriesStealthMode) -> Self {
        match raw {
            tl::enums::StoriesStealthMode::Mode(m) => Self {
                active_until_date: m.active_until_date,
                cooldown_until_date: m.cooldown_until_date,
            },
        }
    }
}

/// Response from [`Client::get_all_stories`].
#[derive(Clone, Debug, PartialEq)]
pub enum AllStoriesResponse {
    NotModified {
        state: String,
        stealth_mode: StoriesStealthModeInfo,
    },
    Stories {
        has_more: bool,
        count: i32,
        state: String,
        peer_stories: Vec<PeerStoriesFeed>,
        stealth_mode: StoriesStealthModeInfo,
    },
}

impl From<tl::enums::stories::AllStories> for AllStoriesResponse {
    fn from(raw: tl::enums::stories::AllStories) -> Self {
        match raw {
            tl::enums::stories::AllStories::NotModified(n) => Self::NotModified {
                state: n.state,
                stealth_mode: n.stealth_mode.into(),
            },
            tl::enums::stories::AllStories::Stories(a) => Self::Stories {
                has_more: a.has_more,
                count: a.count,
                state: a.state,
                peer_stories: a.peer_stories.into_iter().map(Into::into).collect(),
                stealth_mode: a.stealth_mode.into(),
            },
        }
    }
}

/// Paginated list of stories (`stories.Stories`).
#[derive(Clone, Debug, PartialEq)]
pub struct StoriesPage {
    pub count: i32,
    pub stories: Vec<StoryEntry>,
    pub pinned_to_top: Vec<i32>,
}

impl From<tl::enums::stories::Stories> for StoriesPage {
    fn from(raw: tl::enums::stories::Stories) -> Self {
        match raw {
            tl::enums::stories::Stories::Stories(s) => Self {
                count: s.count,
                stories: s.stories.into_iter().map(Into::into).collect(),
                pinned_to_top: s.pinned_to_top.unwrap_or_default(),
            },
        }
    }
}

/// One viewer or repost entry in a story's views list (`StoryView`).
#[derive(Clone, Debug, PartialEq)]
pub enum StoryViewerInfo {
    User {
        user_id: i64,
        date: i32,
        blocked: bool,
        blocked_my_stories_from: bool,
        reaction: Option<tl::enums::Reaction>,
    },
    PublicForward {
        blocked: bool,
        blocked_my_stories_from: bool,
        message: Box<tl::enums::Message>,
    },
    PublicRepost {
        blocked: bool,
        blocked_my_stories_from: bool,
        peer_id: PeerId,
        story: Box<StoryEntry>,
    },
}

impl From<tl::enums::StoryView> for StoryViewerInfo {
    fn from(raw: tl::enums::StoryView) -> Self {
        match raw {
            tl::enums::StoryView::View(v) => Self::User {
                user_id: v.user_id,
                date: v.date,
                blocked: v.blocked,
                blocked_my_stories_from: v.blocked_my_stories_from,
                reaction: v.reaction,
            },
            tl::enums::StoryView::PublicForward(f) => Self::PublicForward {
                blocked: f.blocked,
                blocked_my_stories_from: f.blocked_my_stories_from,
                message: Box::new(f.message),
            },
            tl::enums::StoryView::PublicRepost(r) => Self::PublicRepost {
                blocked: r.blocked,
                blocked_my_stories_from: r.blocked_my_stories_from,
                peer_id: r.peer_id.into(),
                story: Box::new(r.story.into()),
            },
        }
    }
}

/// Paginated list of story viewers (`stories.StoryViewsList`).
#[derive(Clone, Debug, PartialEq)]
pub struct StoryViewsPage {
    pub count: i32,
    pub views_count: i32,
    pub forwards_count: i32,
    pub reactions_count: i32,
    pub views: Vec<StoryViewerInfo>,
    pub next_offset: Option<String>,
}

/// Summary of one story album (`StoryAlbum`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoryAlbumInfo {
    pub album_id: i32,
    pub title: String,
}

/// Response from [`Client::get_story_albums`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoryAlbumsResponse {
    NotModified,
    Albums {
        hash: i64,
        albums: Vec<StoryAlbumInfo>,
    },
}

/// Builder for publishing a new story (`stories.sendStory`).
#[derive(Clone, Debug, PartialEq)]
pub struct NewStory {
    pub media: tl::enums::InputMedia,
    pub caption: Option<String>,
    pub entities: Vec<tl::enums::MessageEntity>,
    pub privacy_rules: Vec<tl::enums::InputPrivacyRule>,
    pub pinned: bool,
    pub noforwards: bool,
    pub period: Option<i32>,
    pub albums: Option<Vec<i32>>,
}

impl NewStory {
    /// Start building a story with `media` and default public visibility (`InputPrivacyValueAllowAll`).
    pub fn new(media: tl::enums::InputMedia) -> Self {
        Self {
            media,
            caption: None,
            entities: Vec::new(),
            privacy_rules: vec![tl::enums::InputPrivacyRule::InputPrivacyValueAllowAll],
            pinned: false,
            noforwards: false,
            period: None,
            albums: None,
        }
    }

    /// Set a caption on the story.
    pub fn caption(mut self, caption: impl Into<String>) -> Self {
        self.caption = Some(caption.into());
        self
    }

    /// Pin the story to the peer's profile after expiration.
    pub fn pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }

    /// Prevent viewers from screenshotting/forwarding the story.
    pub fn noforwards(mut self, noforwards: bool) -> Self {
        self.noforwards = noforwards;
        self
    }

    /// Override the story lifetime in seconds (e.g. `21600`, `43200`, `86400`, `172800`).
    pub fn period(mut self, period_secs: i32) -> Self {
        self.period = Some(period_secs);
        self
    }
}

/// Patch builder for editing an existing story (`stories.editStory`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoryEdit {
    pub media: Option<tl::enums::InputMedia>,
    /// Replaces both the caption and its entities.
    pub caption: Option<String>,
    /// The entities of the new `caption`, ignored without one.
    pub entities: Option<Vec<tl::enums::MessageEntity>>,
    pub privacy_rules: Option<Vec<tl::enums::InputPrivacyRule>>,
}

pub(crate) fn build_send_story_request(
    peer: PeerRef,
    story: NewStory,
    random_id: i64,
) -> tl::functions::stories::SendStory {
    let privacy_rules = if story.privacy_rules.is_empty() {
        vec![tl::enums::InputPrivacyRule::InputPrivacyValueAllowAll]
    } else {
        story.privacy_rules
    };
    let entities = if story.entities.is_empty() {
        None
    } else {
        Some(story.entities)
    };
    tl::functions::stories::SendStory {
        pinned: story.pinned,
        noforwards: story.noforwards,
        fwd_modified: false,
        peer: peer.into(),
        media: story.media,
        media_areas: None,
        caption: story.caption,
        entities,
        privacy_rules,
        random_id,
        period: story.period,
        fwd_from_id: None,
        fwd_from_story: None,
        albums: story.albums,
        music: None,
    }
}

pub(crate) fn build_edit_story_request(
    peer: PeerRef,
    id: i32,
    edit: StoryEdit,
) -> tl::functions::stories::EditStory {
    tl::functions::stories::EditStory {
        peer: peer.into(),
        id,
        media: edit.media,
        media_areas: None,
        // Both must be present if one is.
        entities: edit
            .caption
            .is_some()
            .then(|| edit.entities.unwrap_or_default()),
        caption: edit.caption,
        privacy_rules: edit.privacy_rules,
        music: None,
    }
}

impl Client {
    /// Query how many more stories can currently be posted to `peer` (`stories.canSendStory`).
    pub async fn can_send_story(&self, peer: impl Into<PeerRef>) -> Result<i32, InvocationError> {
        let raw = self
            .invoke(&tl::functions::stories::CanSendStory {
                peer: peer.into().into(),
            })
            .await?;
        let tl::enums::stories::CanSendStoryCount::Count(c) = raw;
        Ok(c.count_remains)
    }

    /// Publish a new story on `peer` (`stories.sendStory`).
    pub async fn send_story(
        &self,
        peer: impl Into<PeerRef>,
        story: NewStory,
    ) -> Result<tl::enums::Updates, InvocationError> {
        let req = build_send_story_request(peer.into(), story, generate_random_id());
        self.invoke(&req).await
    }

    /// Edit an existing story's media, caption, entities, or privacy rules (`stories.editStory`).
    pub async fn edit_story(
        &self,
        peer: impl Into<PeerRef>,
        id: i32,
        edit: StoryEdit,
    ) -> Result<tl::enums::Updates, InvocationError> {
        self.invoke(&build_edit_story_request(peer.into(), id, edit))
            .await
    }

    /// Delete one or more stories by ID (`stories.deleteStories`).
    pub async fn delete_stories(
        &self,
        peer: impl Into<PeerRef>,
        ids: Vec<i32>,
    ) -> Result<Vec<i32>, InvocationError> {
        self.invoke(&tl::functions::stories::DeleteStories {
            peer: peer.into().into(),
            id: ids,
        })
        .await
    }

    /// Pin or unpin stories on a peer's profile (`stories.togglePinned`).
    pub async fn toggle_stories_pinned(
        &self,
        peer: impl Into<PeerRef>,
        ids: Vec<i32>,
        pinned: bool,
    ) -> Result<Vec<i32>, InvocationError> {
        self.invoke(&tl::functions::stories::TogglePinned {
            peer: peer.into().into(),
            id: ids,
            pinned,
        })
        .await
    }

    /// Fetch the account's active or hidden stories feed (`stories.getAllStories`).
    pub async fn get_all_stories(
        &self,
        next: bool,
        hidden: bool,
        state: Option<String>,
    ) -> Result<AllStoriesResponse, InvocationError> {
        let raw = self
            .invoke(&tl::functions::stories::GetAllStories {
                next,
                hidden,
                state,
            })
            .await?;
        Ok(raw.into())
    }

    /// Fetch active stories posted by a specific `peer` (`stories.getPeerStories`).
    pub async fn get_peer_stories(
        &self,
        peer: impl Into<PeerRef>,
    ) -> Result<PeerStoriesFeed, InvocationError> {
        let raw = self
            .invoke(&tl::functions::stories::GetPeerStories {
                peer: peer.into().into(),
            })
            .await?;
        let tl::enums::stories::PeerStories::Stories(s) = raw;
        Ok(s.stories.into())
    }

    /// Fetch stories pinned to `peer`'s profile (`stories.getPinnedStories`).
    pub async fn get_pinned_stories(
        &self,
        peer: impl Into<PeerRef>,
        offset_id: i32,
        limit: i32,
    ) -> Result<StoriesPage, InvocationError> {
        let raw = self
            .invoke(&tl::functions::stories::GetPinnedStories {
                peer: peer.into().into(),
                offset_id,
                limit,
            })
            .await?;
        Ok(raw.into())
    }

    /// Fetch archived stories for `peer` (`stories.getStoriesArchive`).
    pub async fn get_stories_archive(
        &self,
        peer: impl Into<PeerRef>,
        offset_id: i32,
        limit: i32,
    ) -> Result<StoriesPage, InvocationError> {
        let raw = self
            .invoke(&tl::functions::stories::GetStoriesArchive {
                peer: peer.into().into(),
                offset_id,
                limit,
            })
            .await?;
        Ok(raw.into())
    }

    /// Fetch specific stories by ID (`stories.getStoriesByID`).
    pub async fn get_stories_by_id(
        &self,
        peer: impl Into<PeerRef>,
        ids: Vec<i32>,
    ) -> Result<StoriesPage, InvocationError> {
        let raw = self
            .invoke(&tl::functions::stories::GetStoriesById {
                peer: peer.into().into(),
                id: ids,
            })
            .await?;
        Ok(raw.into())
    }

    /// Mark stories up to `max_id` as read (`stories.readStories`).
    pub async fn read_stories(
        &self,
        peer: impl Into<PeerRef>,
        max_id: i32,
    ) -> Result<Vec<i32>, InvocationError> {
        self.invoke(&tl::functions::stories::ReadStories {
            peer: peer.into().into(),
            max_id,
        })
        .await
    }

    /// Increment view counters for stories (`stories.incrementStoryViews`).
    pub async fn increment_story_views(
        &self,
        peer: impl Into<PeerRef>,
        ids: Vec<i32>,
    ) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::stories::IncrementStoryViews {
            peer: peer.into().into(),
            id: ids,
        })
        .await
    }

    /// Fetch the paginated list of viewers for a story (`stories.getStoryViewsList`).
    pub async fn get_story_views_list(
        &self,
        peer: impl Into<PeerRef>,
        id: i32,
        offset: impl Into<String>,
        limit: i32,
    ) -> Result<StoryViewsPage, InvocationError> {
        let raw = self
            .invoke(&tl::functions::stories::GetStoryViewsList {
                just_contacts: false,
                reactions_first: true,
                forwards_first: false,
                peer: peer.into().into(),
                q: None,
                id,
                offset: offset.into(),
                limit,
            })
            .await?;
        let tl::enums::stories::StoryViewsList::List(l) = raw;
        Ok(StoryViewsPage {
            count: l.count,
            views_count: l.views_count,
            forwards_count: l.forwards_count,
            reactions_count: l.reactions_count,
            views: l.views.into_iter().map(Into::into).collect(),
            next_offset: l.next_offset,
        })
    }

    /// Export a shareable `t.me` link to a story (`stories.exportStoryLink`).
    pub async fn export_story_link(
        &self,
        peer: impl Into<PeerRef>,
        id: i32,
    ) -> Result<String, InvocationError> {
        let raw = self
            .invoke(&tl::functions::stories::ExportStoryLink {
                peer: peer.into().into(),
                id,
            })
            .await?;
        let tl::enums::ExportedStoryLink::Link(l) = raw;
        Ok(l.link)
    }

    /// React to (or clear reaction on) a story (`stories.sendReaction`).
    pub async fn send_story_reaction(
        &self,
        peer: impl Into<PeerRef>,
        story_id: i32,
        reaction: tl::enums::Reaction,
        add_to_recent: bool,
    ) -> Result<tl::enums::Updates, InvocationError> {
        self.invoke(&tl::functions::stories::SendReaction {
            add_to_recent,
            peer: peer.into().into(),
            story_id,
            reaction,
        })
        .await
    }

    /// Activate Telegram Stories stealth mode (`stories.activateStealthMode`).
    pub async fn activate_stories_stealth_mode(
        &self,
        past: bool,
        future: bool,
    ) -> Result<tl::enums::Updates, InvocationError> {
        self.invoke(&tl::functions::stories::ActivateStealthMode { past, future })
            .await
    }

    /// Hide or unhide a peer's stories from the main feed (`stories.togglePeerStoriesHidden`).
    pub async fn toggle_peer_stories_hidden(
        &self,
        peer: impl Into<PeerRef>,
        hidden: bool,
    ) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::stories::TogglePeerStoriesHidden {
            peer: peer.into().into(),
            hidden,
        })
        .await
    }

    /// List story albums on `peer`'s profile (`stories.getAlbums`).
    pub async fn get_story_albums(
        &self,
        peer: impl Into<PeerRef>,
        hash: i64,
    ) -> Result<StoryAlbumsResponse, InvocationError> {
        let raw = self
            .invoke(&tl::functions::stories::GetAlbums {
                peer: peer.into().into(),
                hash,
            })
            .await?;
        Ok(match raw {
            tl::enums::stories::Albums::NotModified => StoryAlbumsResponse::NotModified,
            tl::enums::stories::Albums::Albums(a) => StoryAlbumsResponse::Albums {
                hash: a.hash,
                albums: a
                    .albums
                    .into_iter()
                    .map(|al| match al {
                        tl::enums::StoryAlbum::Album(al) => StoryAlbumInfo {
                            album_id: al.album_id,
                            title: al.title,
                        },
                    })
                    .collect(),
            },
        })
    }
}

#[cfg(test)]
mod tests;
