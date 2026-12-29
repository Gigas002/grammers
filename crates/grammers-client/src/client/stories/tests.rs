// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_session::types::{PeerAuth, PeerId, PeerRef};
use grammers_tl_types::{self as tl, Deserializable, Serializable};

use super::{
    AllStoriesResponse, NewStory, StoriesPage, StoryEdit, StoryEntry, StoryViewerInfo,
    build_edit_story_request, build_send_story_request,
};

#[test]
fn story_entry_decodes_deleted_skipped_and_full_item() {
    let deleted = StoryEntry::from(tl::enums::StoryItem::Deleted(tl::types::StoryItemDeleted {
        id: 1,
    }));
    assert_eq!(deleted.id(), 1);

    let skipped = StoryEntry::from(tl::enums::StoryItem::Skipped(tl::types::StoryItemSkipped {
        close_friends: true,
        live: false,
        id: 2,
        date: 100,
        expire_date: 200,
    }));
    assert_eq!(skipped.id(), 2);

    let full = StoryEntry::from(tl::enums::StoryItem::Item(Box::new(tl::types::StoryItem {
        pinned: true,
        public: true,
        close_friends: false,
        min: false,
        noforwards: true,
        edited: false,
        contacts: false,
        selected_contacts: false,
        out: true,
        id: 3,
        date: 300,
        from_id: Some(tl::types::PeerUser { user_id: 42 }.into()),
        fwd_from: None,
        expire_date: 400,
        caption: Some("hello story".to_owned()),
        entities: None,
        media: tl::enums::MessageMedia::Empty,
        media_areas: None,
        privacy: None,
        views: Some(
            tl::types::StoryViews {
                has_viewers: true,
                views_count: 15,
                forwards_count: Some(2),
                reactions: None,
                reactions_count: Some(4),
                recent_viewers: Some(vec![7, 8]),
            }
            .into(),
        ),
        sent_reaction: None,
        albums: Some(vec![10]),
        music: None,
    })));
    assert_eq!(full.id(), 3);
    match full {
        StoryEntry::Item(d) => {
            assert!(d.pinned);
            assert!(d.noforwards);
            assert!(d.outgoing);
            assert_eq!(d.from_id, Some(PeerId::user(42).expect("valid user")));
            assert_eq!(d.caption.as_deref(), Some("hello story"));
            let views = d.views.expect("views present");
            assert_eq!(views.views_count, 15);
            assert_eq!(views.recent_viewers, vec![7, 8]);
            assert_eq!(d.albums, vec![10]);
        }
        other => panic!("expected Item, got {other:?}"),
    }
}

#[test]
fn all_stories_and_viewers_decode_cleanly() {
    let all = AllStoriesResponse::from(tl::enums::stories::AllStories::Stories(
        tl::types::stories::AllStories {
            has_more: false,
            count: 1,
            state: "st-1".to_owned(),
            peer_stories: vec![
                tl::types::PeerStories {
                    peer: tl::types::PeerUser { user_id: 5 }.into(),
                    max_read_id: Some(3),
                    stories: vec![tl::types::StoryItemDeleted { id: 3 }.into()],
                }
                .into(),
            ],
            chats: Vec::new(),
            users: Vec::new(),
            stealth_mode: tl::types::StoriesStealthMode {
                active_until_date: Some(999),
                cooldown_until_date: None,
            }
            .into(),
        },
    ));
    match all {
        AllStoriesResponse::Stories {
            count,
            peer_stories,
            stealth_mode,
            ..
        } => {
            assert_eq!(count, 1);
            assert_eq!(peer_stories.len(), 1);
            assert_eq!(peer_stories[0].max_read_id, Some(3));
            assert_eq!(stealth_mode.active_until_date, Some(999));
        }
        other => panic!("expected Stories, got {other:?}"),
    }

    let page = StoriesPage::from(tl::enums::stories::Stories::Stories(
        tl::types::stories::Stories {
            count: 1,
            stories: vec![tl::types::StoryItemDeleted { id: 9 }.into()],
            pinned_to_top: Some(vec![9]),
            chats: Vec::new(),
            users: Vec::new(),
        },
    ));
    assert_eq!(page.pinned_to_top, vec![9]);

    let viewer = StoryViewerInfo::from(tl::enums::StoryView::View(tl::types::StoryView {
        blocked: false,
        blocked_my_stories_from: true,
        user_id: 77,
        date: 1234,
        reaction: None,
    }));
    match viewer {
        StoryViewerInfo::User {
            user_id,
            blocked_my_stories_from,
            ..
        } => {
            assert_eq!(user_id, 77);
            assert!(blocked_my_stories_from);
        }
        other => panic!("expected User viewer, got {other:?}"),
    }
}

#[test]
fn new_story_builder_defaults_privacy_and_sets_flags() {
    let peer = PeerRef {
        id: PeerId::user(12).expect("valid user"),
        auth: PeerAuth::from_hash(0),
    };
    let mut story = NewStory::new(tl::enums::InputMedia::Empty)
        .caption("sunset")
        .pinned(true)
        .noforwards(true)
        .period(86_400);
    story.privacy_rules.clear();

    let req = build_send_story_request(peer, story, 12345);
    assert!(req.pinned);
    assert!(req.noforwards);
    assert_eq!(req.caption.as_deref(), Some("sunset"));
    assert_eq!(req.period, Some(86_400));
    assert_eq!(req.random_id, 12345);
    assert_eq!(
        req.privacy_rules,
        vec![tl::enums::InputPrivacyRule::InputPrivacyValueAllowAll]
    );
}

#[test]
fn story_edits_have_both_caption_and_entities_or_none() {
    let peer = PeerRef {
        id: PeerId::user(12).expect("valid user"),
        auth: PeerAuth::from_hash(0),
    };
    let entities = vec![
        tl::types::MessageEntityBold {
            offset: 0,
            length: 1,
        }
        .into(),
    ];
    for (caption, entities) in [
        (Some("sunset".to_owned()), None),
        (Some("sunset".to_owned()), Some(entities.clone())),
        (None, Some(entities)),
        (None, None),
    ] {
        let req = build_edit_story_request(
            peer,
            3,
            StoryEdit {
                caption: caption.clone(),
                entities,
                ..Default::default()
            },
        );
        assert_eq!(req.caption, caption);
        assert_eq!(
            tl::functions::stories::EditStory::from_boxed_bytes(&req.to_bytes()).as_ref(),
            Ok(&req)
        );
    }
}
