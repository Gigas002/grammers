use super::*;

#[test]
fn decode_forum_topics_attaches_last_message_draft_and_cursors() {
    let raw = tl::types::messages::ForumTopics {
        order_by_create_date: false,
        top_icons: None,
        count: 2,
        topics: vec![
            tl::types::ForumTopic {
                my: true,
                closed: false,
                pinned: true,
                short: false,
                hidden: false,
                title_missing: false,
                id: 10,
                date: 1000,
                peer: tl::types::PeerChannel { channel_id: 99 }.into(),
                title: "General".into(),
                icon_color: 0x6fb9f0,
                icon_emoji_id: Some(777),
                top_message: 500,
                read_inbox_max_id: 499,
                read_outbox_max_id: 500,
                unread_count: 1,
                unread_mentions_count: 0,
                unread_reactions_count: 0,
                unread_poll_votes_count: 0,
                from_id: tl::types::PeerUser { user_id: 1 }.into(),
                notify_settings: tl::types::PeerNotifySettings {
                    show_previews: None,
                    silent: None,
                    mute_until: None,
                    ios_sound: None,
                    android_sound: None,
                    other_sound: None,
                    stories_muted: None,
                    stories_hide_sender: None,
                    stories_ios_sound: None,
                    stories_android_sound: None,
                    stories_other_sound: None,
                }
                .into(),
                draft: Some(
                    tl::types::DraftMessage {
                        no_webpage: false,
                        invert_media: false,
                        reply_to: None,
                        message: "unsent reply".into(),
                        entities: None,
                        date: 1050,
                        media: None,
                        effect: None,
                        suggested_post: None,
                        ai_style: None,
                        rich_message: None,
                    }
                    .into(),
                ),
            }
            .into(),
            tl::types::ForumTopicDeleted { id: 11 }.into(),
        ],
        messages: vec![
            tl::types::Message {
                out: false,
                mentioned: false,
                media_unread: false,
                silent: false,
                post: false,
                from_scheduled: false,
                legacy: false,
                edit_hide: false,
                pinned: false,
                noforwards: false,
                invert_media: false,
                offline: false,
                video_processing_pending: false,
                paid_suggested_post_stars: false,
                paid_suggested_post_ton: false,
                id: 500,
                from_id: None,
                from_boosts_applied: None,
                from_rank: None,
                peer_id: tl::types::PeerChannel { channel_id: 99 }.into(),
                saved_peer_id: None,
                fwd_from: None,
                via_bot_id: None,
                via_business_bot_id: None,
                reply_to: None,
                date: 1234,
                message: "latest snippet".into(),
                media: None,
                reply_markup: None,
                entities: None,
                views: None,
                forwards: None,
                replies: None,
                edit_date: None,
                post_author: None,
                grouped_id: None,
                reactions: None,
                restriction_reason: None,
                ttl_period: None,
                quick_reply_shortcut_id: None,
                effect: None,
                factcheck: None,
                report_delivery_until_date: None,
                paid_message_stars: None,
                suggested_post: None,
                schedule_repeat_period: None,
                summary_from_language: None,
                rich_message: None,
                guestchat_via_from: None,
            }
            .into(),
        ],
        chats: vec![],
        users: vec![],
        pts: 1,
    };

    let page = decode_forum_topics_page(raw);
    assert_eq!(page.count, 2);
    assert_eq!(page.topics.len(), 1);
    let t = &page.topics[0];
    assert_eq!(t.id, 10);
    assert_eq!(t.title, "General");
    assert_eq!(t.draft_text.as_deref(), Some("unsent reply"));
    assert_eq!(t.last_message_text.as_deref(), Some("latest snippet"));
    assert_eq!(t.last_message_date, Some(1234));
    assert_eq!(
        (
            page.next_offset_date,
            page.next_offset_id,
            page.next_offset_topic
        ),
        (1234, 500, 10)
    );
}
