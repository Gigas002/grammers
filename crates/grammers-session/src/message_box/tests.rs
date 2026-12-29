// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::cell::RefCell;
use std::ops::Add;
use std::time::Duration;

use grammers_tl_types as tl;

use super::defs::{
    Gap, MessageBox, MessageBoxes, NO_DATE, NO_PTS, NO_SEQ, NO_UPDATES_TIMEOUT, State,
    UpdateAndPeers,
};
use super::{PrematureEndReason, next_updates_deadline};
use crate::message_box::POSSIBLE_GAP_TIMEOUT;
use crate::message_box::defs::UpdatesLike;
use crate::types::{ChannelState, UpdatesState};

thread_local! {
    static NOW: RefCell<Instant> = const { RefCell::new(Instant(Duration::ZERO)) };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Instant(Duration);

impl Instant {
    pub fn now() -> Self {
        NOW.with_borrow(|now| *now)
    }
}

impl Add<Duration> for Instant {
    type Output = Self;

    fn add(self, rhs: Duration) -> Self::Output {
        Self(self.0 + rhs)
    }
}

fn reset_time() {
    NOW.with_borrow_mut(|now| now.0 = Duration::ZERO);
}

fn advance_time_by(duration: Duration) {
    NOW.with_borrow_mut(|now| now.0 += duration);
}

fn state(date: i32, seq: i32, pts: i32, qts: i32) -> tl::types::updates::State {
    tl::types::updates::State {
        pts,
        qts,
        date,
        seq,
        unread_count: 0,
    }
}

fn update(pts: i32) -> tl::enums::Update {
    tl::enums::Update::DeleteMessages(tl::types::UpdateDeleteMessages {
        messages: Vec::new(),
        pts,
        pts_count: 1,
    })
}

fn updates(date: i32, seq: i32, pts: i32) -> UpdatesLike {
    UpdatesLike::Updates(tl::enums::Updates::Updates(tl::types::Updates {
        updates: vec![update(pts)],
        users: Vec::new(),
        chats: Vec::new(),
        date,
        seq,
    }))
}

fn channel_update(channel_id: i64, pts: i32) -> tl::enums::Update {
    tl::enums::Update::DeleteChannelMessages(tl::types::UpdateDeleteChannelMessages {
        channel_id,
        messages: Vec::new(),
        pts,
        pts_count: 1,
    })
}

fn channel_updates(channel_id: i64, date: i32, seq: i32, pts: i32) -> UpdatesLike {
    UpdatesLike::Updates(tl::enums::Updates::Updates(tl::types::Updates {
        updates: vec![channel_update(channel_id, pts)],
        users: Vec::new(),
        chats: Vec::new(),
        date,
        seq,
    }))
}

fn updates_ok(date: i32, seq: i32, pts: i32) -> Result<UpdateAndPeers, Gap> {
    Ok((
        vec![(
            update(pts),
            State {
                date,
                seq,
                message_box: Some(MessageBox::Common { pts }),
            },
        )],
        Vec::new(),
        Vec::new(),
    ))
}

fn merge_updates(updates: Vec<Result<UpdateAndPeers, Gap>>) -> Result<UpdateAndPeers, Gap> {
    updates
        .into_iter()
        .collect::<Result<Vec<_>, _>>()
        .map(|updates| {
            updates
                .into_iter()
                .fold((Vec::new(), Vec::new(), Vec::new()), |mut result, tuple| {
                    result.0.extend(tuple.0);
                    result.1.extend(tuple.1);
                    result.2.extend(tuple.2);
                    result
                })
        })
}

fn get_difference(date: i32, pts: i32, qts: i32) -> tl::functions::updates::GetDifference {
    tl::functions::updates::GetDifference {
        pts,
        pts_limit: None,
        pts_total_limit: None,
        date,
        qts,
        qts_limit: None,
    }
}

fn get_channel_difference(id: i64, pts: i32) -> tl::functions::updates::GetChannelDifference {
    tl::functions::updates::GetChannelDifference {
        force: false,
        channel: tl::enums::InputChannel::Channel(tl::types::InputChannel {
            channel_id: id,
            access_hash: 0,
        }),
        filter: tl::enums::ChannelMessagesFilter::Empty,
        pts,
        limit: 0,
    }
}

#[test]
fn test_connect_flow_empty() {
    reset_time();
    let state = UpdatesState {
        pts: NO_PTS,
        qts: NO_PTS,
        date: NO_DATE,
        seq: NO_SEQ,
        channels: Vec::new(),
    };
    let message_boxes = MessageBoxes::load(state.clone());

    assert!(message_boxes.is_empty());
    assert_eq!(message_boxes.get_difference(), None);
    assert_eq!(message_boxes.get_channel_difference(), None);
    assert_eq!(message_boxes.session_state(), state)
}

#[test]
fn test_connect_flow_with_data() {
    reset_time();
    let state = UpdatesState {
        pts: 12,
        qts: 34,
        date: 56,
        seq: 78,
        channels: vec![ChannelState { id: 43, pts: 21 }],
    };
    let message_boxes = MessageBoxes::load(state.clone());

    assert!(!message_boxes.is_empty());
    assert_eq!(
        message_boxes.get_difference(),
        Some(get_difference(56, 12, 34))
    );
    assert_eq!(
        message_boxes.get_channel_difference(),
        Some(get_channel_difference(43, 21))
    );
    assert_eq!(message_boxes.session_state(), state)
}

#[test]
fn test_complete_login_flow() {
    reset_time();
    let mut message_boxes = MessageBoxes::new();
    assert!(message_boxes.is_empty());

    message_boxes.set_state(state(56, 78, 12, 34));
    assert!(!message_boxes.is_empty());
    assert_eq!(message_boxes.get_difference(), None);
    assert_eq!(message_boxes.get_channel_difference(), None);
    assert_eq!(
        message_boxes.session_state(),
        UpdatesState {
            pts: 12,
            qts: 34,
            date: 56,
            seq: 78,
            channels: Vec::new()
        }
    )
}

#[test]
fn test_iter_dialogs_flow() {
    reset_time();
    let mut message_boxes = MessageBoxes::new();

    message_boxes.try_set_channel_state(98, 76);
    message_boxes.try_set_channel_state(54, 32);
    message_boxes.try_set_channel_state(98, 10);

    assert_eq!(
        message_boxes.session_state(),
        UpdatesState {
            channels: vec![
                // Notably: sorted, and only the first set is kept.
                ChannelState { id: 54, pts: 32 },
                ChannelState { id: 98, pts: 76 },
            ],
            ..message_boxes.session_state()
        }
    )
}

#[test]
fn test_next_raw_update_flow_empty() {
    reset_time();
    let mut message_boxes = MessageBoxes::new();

    let deadline = next_updates_deadline();
    assert_eq!(message_boxes.check_deadlines(), deadline);
    assert_eq!(message_boxes.get_difference(), None);
    assert_eq!(message_boxes.get_channel_difference(), None);

    advance_time_by(NO_UPDATES_TIMEOUT / 2); // assert unchanged since previous deadline was not met yet
    assert_eq!(message_boxes.check_deadlines(), deadline);
    assert_eq!(message_boxes.get_difference(), None);
    assert_eq!(message_boxes.get_channel_difference(), None);

    advance_time_by(NO_UPDATES_TIMEOUT); // assert changed to avoid sleeping with no delay
    assert_eq!(message_boxes.check_deadlines(), next_updates_deadline());
    assert_eq!(message_boxes.get_difference(), None);
    assert_eq!(message_boxes.get_channel_difference(), None);

    advance_time_by(NO_UPDATES_TIMEOUT + Duration::from_secs(1)); // assert change based on now, not last deadline
    assert_eq!(message_boxes.check_deadlines(), next_updates_deadline());
    assert_eq!(message_boxes.get_difference(), None);
    assert_eq!(message_boxes.get_channel_difference(), None);
}

#[test]
fn test_next_raw_update_flow_common_timeout() {
    reset_time();
    let mut message_boxes = MessageBoxes::new();
    message_boxes.set_state(state(56, 78, 12, 34));

    advance_time_by(NO_UPDATES_TIMEOUT);

    assert_eq!(message_boxes.get_difference(), None);
    assert_eq!(message_boxes.check_deadlines(), Instant::now());
    assert_eq!(
        message_boxes.get_difference(),
        Some(get_difference(56, 12, 34))
    );

    message_boxes
        .apply_difference(tl::types::updates::DifferenceEmpty { date: 90, seq: 91 }.into());

    assert_eq!(message_boxes.get_difference(), None);
    assert_eq!(message_boxes.check_deadlines(), next_updates_deadline());
    assert_eq!(
        message_boxes.session_state(),
        UpdatesState {
            pts: 12,
            qts: 34,
            date: 90,
            seq: 91,
            channels: Vec::new()
        }
    );
}

#[test]
fn test_next_raw_update_flow_channel_timeout() {
    reset_time();
    let mut message_boxes = MessageBoxes::new();
    message_boxes.try_set_channel_state(12, 34);

    advance_time_by(NO_UPDATES_TIMEOUT);

    assert_eq!(message_boxes.get_channel_difference(), None);
    assert_eq!(message_boxes.check_deadlines(), Instant::now());
    assert_eq!(
        message_boxes.get_channel_difference(),
        Some(get_channel_difference(12, 34))
    );

    message_boxes.apply_channel_difference(
        tl::types::updates::ChannelDifferenceEmpty {
            r#final: true,
            pts: 56,
            timeout: None,
        }
        .into(),
    );

    assert_eq!(message_boxes.get_difference(), None);
    assert_eq!(message_boxes.check_deadlines(), next_updates_deadline());
    assert_eq!(
        message_boxes.session_state(),
        UpdatesState {
            channels: vec![ChannelState { id: 12, pts: 56 }],
            ..message_boxes.session_state()
        }
    );
}

#[test]
fn test_next_raw_update_flow_channel_issues() {
    reset_time();
    let mut message_boxes = MessageBoxes::new();
    message_boxes.try_set_channel_state(12, 34);

    advance_time_by(NO_UPDATES_TIMEOUT);
    assert_eq!(message_boxes.check_deadlines(), Instant::now());
    assert!(message_boxes.get_channel_difference().is_some());

    message_boxes.end_channel_difference(PrematureEndReason::TemporaryServerIssues);
    assert!(message_boxes.get_channel_difference().is_none());
    assert_eq!(
        message_boxes.session_state(),
        UpdatesState {
            channels: vec![ChannelState { id: 12, pts: 34 }],
            ..message_boxes.session_state()
        }
    );
}

#[test]
fn test_next_raw_update_flow_channel_ban() {
    reset_time();
    let mut message_boxes = MessageBoxes::new();
    message_boxes.try_set_channel_state(12, 34);

    advance_time_by(NO_UPDATES_TIMEOUT);
    assert_eq!(message_boxes.check_deadlines(), Instant::now());
    assert!(message_boxes.get_channel_difference().is_some());

    message_boxes.end_channel_difference(PrematureEndReason::Banned);
    assert!(message_boxes.get_channel_difference().is_none());
    assert_eq!(
        message_boxes.session_state(),
        UpdatesState {
            channels: vec![],
            ..message_boxes.session_state()
        }
    );
}

#[test]
fn test_next_raw_update_flow_no_new_get_diff_if_already_fetching() {
    reset_time();
    let mut message_boxes = MessageBoxes::new();

    // t(0) = first channel registers timeout at t(3)
    message_boxes.try_set_channel_state(11, 12);
    let expected_first_deadline = next_updates_deadline();

    // t(2) = second and third channel register timeout at t(5)
    advance_time_by(2 * (NO_UPDATES_TIMEOUT / 3));
    message_boxes.try_set_channel_state(21, 22);
    message_boxes.try_set_channel_state(31, 32);
    let expected_second_deadline = next_updates_deadline();

    // t(4) = first channel times out
    advance_time_by(2 * (NO_UPDATES_TIMEOUT / 3));
    assert_eq!(message_boxes.check_deadlines(), expected_first_deadline);
    assert_eq!(
        message_boxes.get_channel_difference(),
        Some(get_channel_difference(11, 12))
    );

    // t(6) = second and third channel should have timed out by now, but didn't yet
    advance_time_by(2 * (NO_UPDATES_TIMEOUT / 3));
    message_boxes.end_channel_difference(PrematureEndReason::TemporaryServerIssues);
    assert_eq!(message_boxes.get_channel_difference(), None);

    // t(6) = checking deadlines now triggers difference for second and third
    assert_eq!(message_boxes.check_deadlines(), expected_second_deadline);
    assert_eq!(
        message_boxes.get_channel_difference(),
        Some(get_channel_difference(21, 22))
    );
    message_boxes.end_channel_difference(PrematureEndReason::TemporaryServerIssues);
    assert_eq!(
        message_boxes.get_channel_difference(),
        Some(get_channel_difference(31, 32))
    );
    message_boxes.end_channel_difference(PrematureEndReason::TemporaryServerIssues);
    assert_eq!(message_boxes.get_channel_difference(), None);
}

#[test]
fn test_process_socket_updates_flow_already_processed() {
    reset_time();
    let mut message_boxes = MessageBoxes::new();

    message_boxes.set_state(state(12, 34, 56, 78));

    for (seq, pts) in [
        (33, 57),     // seq already applied (<)
        (34, 57),     // seq already applied (=)
        (35, 55),     // seq ok (>), pts already applied (<)
        (35, 56),     // seq ok (>), pts already applied (=)
        (NO_PTS, 55), // seq ok (0), pts already applied (<)
        (NO_PTS, 56), // seq ok (0), pts already applied (=)
    ] {
        assert_eq!(
            message_boxes.process_updates(updates(13, seq, pts)), // date doesn't matter
            Ok((Vec::new(), Vec::new(), Vec::new()))
        );
    }
}

#[test]
fn test_process_socket_updates_flow_common_already_applied() {
    reset_time();
    let mut message_boxes = MessageBoxes::new();

    message_boxes.set_state(state(12, 34, 56, 78));

    for (seq, pts) in [
        (33, 57),     // seq already applied (<)
        (34, 57),     // seq already applied (=)
        (35, 55),     // seq ok (>), pts already applied (<)
        (35, 56),     // seq ok (>), pts already applied (=)
        (NO_PTS, 55), // seq ok (0), pts already applied (<)
        (NO_PTS, 56), // seq ok (0), pts already applied (=)
    ] {
        assert_eq!(
            message_boxes.process_updates(updates(13, seq, pts)), // date doesn't matter
            Ok((Vec::new(), Vec::new(), Vec::new()))
        );
    }
}

#[test]
fn test_process_socket_updates_flow_common_difference_ok() {
    reset_time();
    let mut message_boxes = MessageBoxes::new();

    message_boxes.set_state(state(12, 34, 56, 78));
    message_boxes.try_begin_get_diff(super::Key::Common);

    assert_eq!(
        message_boxes.get_difference(),
        Some(get_difference(12, 56, 78))
    );
    assert_eq!(
        message_boxes.process_updates(updates(NO_DATE, NO_SEQ, 57)),
        updates_ok(12, 34, 57)
    );
}

#[test]
fn test_process_socket_updates_flow_common_ok() {
    reset_time();
    let mut message_boxes = MessageBoxes::new();

    message_boxes.set_state(state(12, 34, 56, 78));

    assert_eq!(
        message_boxes.process_updates(updates(NO_DATE, NO_SEQ, 57)),
        updates_ok(12, 34, 57)
    );
    assert_eq!(
        message_boxes.process_updates(updates(NO_DATE, 35, 58)),
        updates_ok(12, 35, 58)
    );
    assert_eq!(
        message_boxes.process_updates(updates(13, 36, 59)),
        updates_ok(13, 36, 59)
    );
    assert_eq!(
        message_boxes.process_updates(updates(14, NO_SEQ, 60)),
        updates_ok(14, 36, 60)
    );
}

#[test]
fn test_process_socket_updates_flow_common_seq_gap() {
    reset_time();
    let mut message_boxes = MessageBoxes::new();

    message_boxes.set_state(state(12, 34, 56, 78));

    assert_eq!(message_boxes.process_updates(updates(13, 36, 57)), Err(Gap));
    assert_eq!(
        message_boxes.get_difference(),
        Some(get_difference(12, 56, 78))
    );
}

#[test]
fn test_process_socket_updates_flow_common_pts_possible_gap_resolves() {
    reset_time();
    let mut message_boxes = MessageBoxes::new();

    message_boxes.set_state(state(12, 34, 56, 78));

    // No additional updates before gap resolves.
    assert_eq!(
        message_boxes.process_updates(updates(NO_DATE, NO_SEQ, 58)),
        Ok((Vec::new(), Vec::new(), Vec::new()))
    );
    advance_time_by(POSSIBLE_GAP_TIMEOUT / 2);
    message_boxes.check_deadlines();
    assert_eq!(
        message_boxes.process_updates(updates(NO_DATE, NO_SEQ, 57)),
        merge_updates(vec![updates_ok(12, 34, 57), updates_ok(12, 34, 58)])
    );

    // One additional update before gap resolves.
    assert_eq!(
        message_boxes.process_updates(updates(NO_DATE, NO_SEQ, 61)),
        Ok((Vec::new(), Vec::new(), Vec::new()))
    );
    advance_time_by(POSSIBLE_GAP_TIMEOUT / 4);
    message_boxes.check_deadlines();
    assert_eq!(
        message_boxes.process_updates(updates(NO_DATE, NO_SEQ, 60)),
        Ok((Vec::new(), Vec::new(), Vec::new()))
    );
    advance_time_by(POSSIBLE_GAP_TIMEOUT / 4);
    message_boxes.check_deadlines();
    assert_eq!(
        message_boxes.process_updates(updates(NO_DATE, NO_SEQ, 59)),
        merge_updates(vec![
            updates_ok(12, 34, 59),
            updates_ok(12, 34, 60),
            updates_ok(12, 34, 61),
        ])
    );
}

#[test]
fn test_process_socket_updates_flow_common_pts_gap() {
    reset_time();
    let mut message_boxes = MessageBoxes::new();

    message_boxes.set_state(state(12, 34, 56, 78));

    assert_eq!(
        message_boxes.process_updates(updates(NO_DATE, NO_SEQ, 58)),
        Ok((Vec::new(), Vec::new(), Vec::new()))
    );
    advance_time_by(3 * (POSSIBLE_GAP_TIMEOUT / 2));
    assert_eq!(message_boxes.get_difference(), None);
    message_boxes.check_deadlines();
    assert_eq!(
        message_boxes.get_difference(),
        Some(get_difference(12, 56, 78))
    );
}

#[test]
fn test_process_socket_updates_trickle_causes_gap() {
    reset_time();
    let gap_deadline: Instant = Instant::now() + POSSIBLE_GAP_TIMEOUT;
    let mut message_boxes = MessageBoxes::new();
    message_boxes.set_state(state(12, 34, 56, 78));

    assert_eq!(
        message_boxes.process_updates(updates(NO_DATE, NO_SEQ, 58)),
        Ok((Vec::new(), Vec::new(), Vec::new()))
    );
    advance_time_by(2 * (POSSIBLE_GAP_TIMEOUT / 5));
    assert_eq!(message_boxes.check_deadlines(), gap_deadline);
    assert_eq!(
        message_boxes.process_updates(updates(NO_DATE, NO_SEQ, 59)),
        Ok((Vec::new(), Vec::new(), Vec::new()))
    );
    advance_time_by(2 * (POSSIBLE_GAP_TIMEOUT / 5));
    assert_eq!(message_boxes.check_deadlines(), gap_deadline);
    assert_eq!(
        message_boxes.process_updates(updates(NO_DATE, NO_SEQ, 60)),
        Ok((Vec::new(), Vec::new(), Vec::new()))
    );
    advance_time_by(2 * (POSSIBLE_GAP_TIMEOUT / 5));
    assert_eq!(message_boxes.check_deadlines(), gap_deadline);
    assert!(message_boxes.get_difference().is_some());
}

#[test]
fn test_process_socket_update_for_new_channel_dispatches_first_update() {
    reset_time();
    let mut message_boxes = MessageBoxes::new();
    let (channel_id, date, seq, pts) = (12, 0, 0, 78);
    let ret = message_boxes.process_updates(channel_updates(channel_id, date, seq, pts));
    assert_eq!(
        ret,
        Ok((
            vec![(
                channel_update(channel_id, pts),
                State {
                    date,
                    seq,
                    message_box: Some(MessageBox::Channel { channel_id, pts })
                }
            )],
            vec![],
            vec![]
        ))
    );
}

#[test]
fn test_common_and_channel_difference_do_not_duplicate_message() {
    reset_time();
    let state = UpdatesState {
        pts: 12,
        qts: 34,
        date: 56,
        seq: 78,
        channels: vec![ChannelState { id: 43, pts: 21 }],
    };
    let mut message_boxes = MessageBoxes::load(state.clone());
    let message = tl::enums::Message::Empty(tl::types::MessageEmpty {
        id: 42,
        peer_id: Some(tl::enums::Peer::Channel(tl::types::PeerChannel {
            channel_id: 43,
        })),
    });
    assert!(
        message_boxes
            .getting_diff_for
            .contains(&super::Key::Channel(43))
    );
    let (updates, _, _) = message_boxes.apply_difference(
        tl::enums::updates::Difference::Difference(tl::types::updates::Difference {
            new_messages: vec![],
            new_encrypted_messages: vec![],
            other_updates: vec![tl::enums::Update::NewChannelMessage(
                tl::types::UpdateNewChannelMessage {
                    message: message.clone(),
                    pts: 23,
                    pts_count: 1,
                },
            )],
            chats: vec![],
            users: vec![],
            topics: None,
            state: tl::enums::updates::State::State(tl::types::updates::State {
                pts: 14,
                qts: 0,
                date: NO_DATE,
                seq: NO_SEQ,
                unread_count: 0,
            }),
        }),
    );
    assert_eq!(updates, vec![]);

    let (updates, _, _) = message_boxes.apply_channel_difference(
        tl::enums::updates::ChannelDifference::Difference(tl::types::updates::ChannelDifference {
            r#final: true,
            pts: 23,
            timeout: None,
            new_messages: vec![message.clone()],
            other_updates: vec![],
            chats: vec![],
            users: vec![],
            topics: None,
        }),
    );

    assert_eq!(updates.len(), 1);
}

#[test]
fn test_out_of_order_updates_resolve_in_pts_order_without_duplicates() {
    reset_time();
    let mut mb = MessageBoxes::load(UpdatesState {
        pts: 10,
        qts: 0,
        date: 100,
        seq: 5,
        channels: vec![],
    });
    // Drain initial catch-up diff marker.
    mb.apply_difference(tl::enums::updates::Difference::Empty(
        tl::types::updates::DifferenceEmpty { date: 100, seq: 5 },
    ));

    // Update pts=12 arrives before pts=11 (out-of-order / possible gap).
    let (res_12, _, _) = mb.process_updates(updates(NO_DATE, NO_SEQ, 12)).unwrap();
    assert!(
        res_12.is_empty(),
        "pts=12 should be buffered until pts=11 arrives"
    );

    // Duplicate pts=10 must be ignored cleanly.
    let (res_dup, _, _) = mb.process_updates(updates(NO_DATE, NO_SEQ, 10)).unwrap();
    assert!(res_dup.is_empty());

    // Now missing pts=11 arrives; both pts=11 and buffered pts=12 are delivered in order.
    let (res_11, _, _) = mb.process_updates(updates(NO_DATE, NO_SEQ, 11)).unwrap();
    assert_eq!(res_11.len(), 2);
    assert_eq!(
        res_11[0].1.message_box,
        Some(MessageBox::Common { pts: 11 })
    );
    assert_eq!(
        res_11[1].1.message_box,
        Some(MessageBox::Common { pts: 12 })
    );
    assert_eq!(mb.session_state().pts, 12);
}

#[test]
fn test_cold_restart_and_multi_hour_offline_gap_recovery_across_channels() {
    reset_time();
    let initial = UpdatesState {
        pts: 100,
        qts: 5,
        date: 1_700_000_000,
        seq: 50,
        channels: vec![
            ChannelState { id: 700, pts: 40 },
            ChannelState { id: 701, pts: 80 },
        ],
    };

    // Cold restart loads persisted state and immediately schedules catch-up diffs.
    let mut mb = MessageBoxes::load(initial);
    // Simulate multi-hour offline gap (4 hours elapsed).
    advance_time_by(Duration::from_secs(4 * 3600));

    // Common difference returns TooLong -> resets common pts cleanly.
    let (common_updates, _, _) = mb.apply_difference(tl::enums::updates::Difference::TooLong(
        tl::types::updates::DifferenceTooLong { pts: 500 },
    ));
    assert!(common_updates.is_empty());
    assert_eq!(mb.session_state().pts, 500);

    // Channel 700 recovers via ChannelDifference::TooLong.
    assert!(mb.getting_diff_for.contains(&super::Key::Channel(700)));
    assert!(mb.getting_diff_for.contains(&super::Key::Channel(701)));
    let _ = mb.apply_channel_difference(tl::enums::updates::ChannelDifference::TooLong(
        tl::types::updates::ChannelDifferenceTooLong {
            r#final: true,
            timeout: None,
            dialog: tl::enums::Dialog::Dialog(tl::types::Dialog {
                pinned: false,
                unread_mark: false,
                view_forum_as_messages: false,
                spam: false,
                peer: tl::enums::Peer::Channel(tl::types::PeerChannel { channel_id: 700 }),
                top_message: 900,
                read_inbox_max_id: 890,
                read_outbox_max_id: 890,
                unread_count: 10,
                unread_mentions_count: 0,
                unread_reactions_count: 0,
                unread_poll_votes_count: 0,
                notify_settings: tl::enums::PeerNotifySettings::Settings(
                    tl::types::PeerNotifySettings {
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
                    },
                ),
                pts: Some(250),
                draft: None,
                folder_id: None,
                ttl_period: None,
            }),
            messages: vec![],
            chats: vec![],
            users: vec![],
            topics: None,
        },
    ));

    // Persisted session state reflects updated pts and survives a second cold restart.
    let saved = mb.session_state();
    assert_eq!(saved.pts, 500);
    assert!(
        saved.channels.iter().any(|c| c.id == 700 && c.pts == 250),
        "channel 700 pts should advance to 250: {:?}",
        saved.channels
    );

    let reloaded = MessageBoxes::load(saved.clone());
    assert_eq!(reloaded.session_state().pts, 500);
    assert!(
        reloaded
            .session_state()
            .channels
            .iter()
            .any(|c| c.id == 700 && c.pts == 250)
    );
}

fn bot_stopped(qts: i32) -> tl::enums::Update {
    tl::enums::Update::BotStopped(tl::types::UpdateBotStopped {
        user_id: 1,
        date: 0,
        stopped: true,
        qts,
    })
}

#[test]
fn test_channel_difference_returns_other_updates() {
    for r#final in [false, true] {
        reset_time();
        let mut message_boxes = MessageBoxes::new();
        message_boxes.try_set_channel_state(12, 34);
        message_boxes.try_begin_get_diff(super::Key::Channel(12));

        let (updates, _, _) = message_boxes.apply_channel_difference(
            tl::types::updates::ChannelDifference {
                r#final,
                pts: 36,
                timeout: None,
                new_messages: vec![],
                other_updates: vec![channel_update(12, 35), channel_update(12, 36)],
                chats: vec![],
                users: vec![],
                topics: None,
            }
            .into(),
        );

        let updates = updates.into_iter().map(|(u, _)| u).collect::<Vec<_>>();
        assert_eq!(updates, [channel_update(12, 35), channel_update(12, 36)]);
        assert_eq!(message_boxes.get_channel_difference().is_none(), r#final);

        // Now that they're applied, receiving them again has to be ignored.
        if r#final {
            let repeated = message_boxes.process_updates(channel_updates(12, 0, 0, 36));
            assert_eq!(repeated, Ok((vec![], vec![], vec![])));
        }
    }
}

#[test]
fn test_account_difference_returns_updates_of_both_boxes() {
    for gap in [super::Key::Common, super::Key::Secondary] {
        reset_time();
        let mut message_boxes = MessageBoxes::new();
        message_boxes.set_state(state(1, 1, 10, 20));
        message_boxes.try_begin_get_diff(gap);

        let (updates, _, _) = message_boxes.apply_difference(
            tl::types::updates::Difference {
                new_messages: vec![],
                new_encrypted_messages: vec![],
                other_updates: vec![update(11), bot_stopped(21)],
                chats: vec![],
                users: vec![],
                topics: None,
                state: state(2, 2, 11, 21).into(),
            }
            .into(),
        );

        let updates = updates.into_iter().map(|(u, _)| u).collect::<Vec<_>>();
        assert_eq!(updates.len(), 2, "gap in {gap:?}: {updates:?}");
        assert!(updates.contains(&update(11)));
        assert!(updates.contains(&bot_stopped(21)));
        assert_eq!(message_boxes.get_difference(), None);
    }
}

#[test]
fn test_channel_too_long_keeps_known_pts() {
    reset_time();
    let mut message_boxes = MessageBoxes::new();
    message_boxes.try_set_channel_state(12, 34);

    for channel_id in [12, 13] {
        let result = message_boxes.process_updates(UpdatesLike::Updates(
            tl::types::UpdateShort {
                update: tl::types::UpdateChannelTooLong {
                    channel_id,
                    pts: Some(500),
                    last_message: None,
                    last_msg_date: None,
                    last_msg_id: None,
                }
                .into(),
                date: 0,
            }
            .into(),
        ));
        assert_eq!(result, Ok((vec![], vec![], vec![])));
    }

    assert_eq!(
        message_boxes.session_state().channels,
        [
            ChannelState { id: 12, pts: 34 },
            ChannelState { id: 13, pts: 500 },
        ]
    );
    assert_eq!(
        message_boxes.get_channel_difference(),
        Some(get_channel_difference(12, 34))
    );
}

#[test]
fn test_secondary_gap_without_common_state() {
    reset_time();
    let bot_stopped_updates = |qts| {
        UpdatesLike::Updates(
            tl::types::UpdateShort {
                update: bot_stopped(qts),
                date: 0,
            }
            .into(),
        )
    };
    let mut message_boxes = MessageBoxes::new();
    message_boxes
        .process_updates(bot_stopped_updates(20))
        .unwrap();
    message_boxes
        .process_updates(bot_stopped_updates(22))
        .unwrap();
    advance_time_by(POSSIBLE_GAP_TIMEOUT);
    message_boxes.check_deadlines();

    assert_eq!(
        message_boxes.get_difference(),
        Some(tl::functions::updates::GetDifference {
            pts_total_limit: Some(1),
            ..get_difference(1, 1, 20)
        })
    );

    // The next gap can be recovered from as usual.
    message_boxes.apply_difference(tl::types::updates::DifferenceTooLong { pts: 10 }.into());
    assert_eq!(message_boxes.get_difference(), None);
    message_boxes
        .process_updates(bot_stopped_updates(23))
        .unwrap();
    advance_time_by(POSSIBLE_GAP_TIMEOUT);
    message_boxes.check_deadlines();
    assert_eq!(
        message_boxes.get_difference(),
        Some(get_difference(1, 10, 20))
    );
}

#[test]
fn test_bot_updates_advance_qts() {
    reset_time();
    let peer: tl::enums::Peer = tl::types::PeerUser { user_id: 1 }.into();
    let message: tl::enums::Message = tl::types::MessageEmpty {
        id: 1,
        peer_id: None,
    }
    .into();
    let updates: Vec<tl::enums::Update> = vec![
        tl::types::UpdateMessagePollVote {
            poll_id: 1,
            peer: peer.clone(),
            options: vec![],
            positions: vec![],
            qts: 1,
        }
        .into(),
        tl::types::UpdateBotBusinessConnect {
            connection: tl::types::BotBusinessConnection {
                disabled: false,
                connection_id: String::new(),
                user_id: 1,
                dc_id: 2,
                date: 3,
                rights: None,
            }
            .into(),
            qts: 2,
        }
        .into(),
        tl::types::UpdateManagedBot {
            user_id: 1,
            bot_id: 2,
            qts: 3,
        }
        .into(),
        tl::types::UpdateBotGuestChatQuery {
            query_id: 1,
            message,
            reference_messages: None,
            qts: 4,
        }
        .into(),
        tl::types::UpdateBotStarsSubscription {
            canceled: false,
            payment_failed: false,
            restored: false,
            user_id: 1,
            payload: vec![],
            qts: 5,
        }
        .into(),
        // Deletes many messages, but it's still one update.
        tl::types::UpdateBotDeleteBusinessMessage {
            connection_id: String::new(),
            peer: peer.clone(),
            messages: vec![1, 2, 3],
            qts: 6,
        }
        .into(),
        bot_stopped(7),
    ];

    let mut message_boxes = MessageBoxes::new();
    for (update, qts) in updates.into_iter().zip(1..) {
        let (received, _, _) = message_boxes
            .process_updates(UpdatesLike::Updates(
                tl::types::UpdateShort {
                    update: update.clone(),
                    date: 0,
                }
                .into(),
            ))
            .unwrap();
        assert_eq!(received.len(), 1, "{update:?} was not processed");
        assert_eq!(received[0].0, update);
        assert_eq!(
            received[0].1.message_box,
            Some(MessageBox::Secondary { qts })
        );
    }
    assert_eq!(message_boxes.session_state().qts, 7);
}

#[test]
fn test_message_widget_data_advances_pts() {
    reset_time();
    let widget_data = |peer: tl::enums::Peer, pts| {
        UpdatesLike::Updates(
            tl::types::UpdateShort {
                update: tl::types::UpdateMessageWidgetData {
                    peer,
                    msg_id: 1,
                    public_data: None,
                    public_data_hash: None,
                    chat_data: None,
                    pts,
                    pts_count: 1,
                }
                .into(),
                date: 0,
            }
            .into(),
        )
    };
    let mut message_boxes = MessageBoxes::new();
    message_boxes
        .process_updates(widget_data(tl::types::PeerUser { user_id: 1 }.into(), 5))
        .unwrap();
    message_boxes
        .process_updates(widget_data(
            tl::types::PeerChannel { channel_id: 12 }.into(),
            6,
        ))
        .unwrap();

    let state = message_boxes.session_state();
    assert_eq!(state.pts, 5);
    assert_eq!(state.channels, [ChannelState { id: 12, pts: 6 }]);
}

#[test]
fn test_unexpected_channel_peers_do_not_panic() {
    reset_time();
    let peer: tl::enums::Peer = tl::types::PeerChannel { channel_id: 12 }.into();
    let message: tl::enums::Message = tl::types::MessageEmpty {
        id: 1,
        peer_id: Some(peer.clone()),
    }
    .into();
    let updates: Vec<tl::enums::Update> = vec![
        tl::types::UpdateNewMessage {
            message: message.clone(),
            pts: 1,
            pts_count: 1,
        }
        .into(),
        tl::types::UpdateEditMessage {
            message,
            pts: 2,
            pts_count: 1,
        }
        .into(),
        tl::types::UpdateReadHistoryInbox {
            folder_id: None,
            peer: peer.clone(),
            top_msg_id: None,
            max_id: 1,
            still_unread_count: 0,
            pts: 3,
            pts_count: 1,
        }
        .into(),
        tl::types::UpdateReadHistoryOutbox {
            peer: peer.clone(),
            max_id: 1,
            pts: 4,
            pts_count: 1,
        }
        .into(),
        tl::types::UpdatePinnedMessages {
            pinned: true,
            peer,
            messages: vec![1],
            pts: 5,
            pts_count: 1,
        }
        .into(),
    ];

    let mut message_boxes = MessageBoxes::new();
    let (received, _, _) = message_boxes
        .process_updates(UpdatesLike::Updates(
            tl::types::Updates {
                updates: updates.clone(),
                users: vec![],
                chats: vec![],
                date: 0,
                seq: 0,
            }
            .into(),
        ))
        .unwrap();
    let received = received.into_iter().map(|(u, _)| u).collect::<Vec<_>>();
    assert_eq!(received, updates);
    assert_eq!(message_boxes.session_state().pts, 5);
}

#[test]
fn test_unexpected_channel_differences_do_not_panic() {
    reset_time();
    advance_time_by(Duration::from_secs(1));
    let mut message_boxes = MessageBoxes::new();
    message_boxes.try_set_channel_state(12, 34);
    message_boxes.try_begin_get_diff(super::Key::Channel(12));

    message_boxes.apply_channel_difference(
        tl::types::updates::ChannelDifferenceTooLong {
            r#final: true,
            timeout: Some(-1),
            topics: None,
            dialog: tl::types::DialogFolder {
                pinned: false,
                folder: tl::types::Folder {
                    autofill_new_broadcasts: false,
                    autofill_public_groups: false,
                    autofill_new_correspondents: false,
                    id: 1,
                    title: String::new(),
                    photo: None,
                }
                .into(),
                peer: tl::types::PeerUser { user_id: 1 }.into(),
                top_message: 1,
                unread_muted_peers_count: 0,
                unread_unmuted_peers_count: 0,
                unread_muted_messages_count: 0,
                unread_unmuted_messages_count: 0,
            }
            .into(),
            messages: vec![],
            chats: vec![],
            users: vec![],
        }
        .into(),
    );

    assert_eq!(message_boxes.get_channel_difference(), None);
    assert_eq!(
        message_boxes.session_state().channels,
        [ChannelState { id: 12, pts: 34 }]
    );
    assert!(message_boxes.check_deadlines() > Instant::now());
}

/// The header of a message that was sent as the given reply, and is only known from the request.
fn sent_reply_header(reply: tl::types::InputReplyToMessage) -> tl::types::MessageReplyHeader {
    reset_time();
    let (updates, _, _) = MessageBoxes::new()
        .process_updates(UpdatesLike::ShortSentMessage {
            request: tl::functions::messages::SendMessage {
                no_webpage: false,
                silent: false,
                background: false,
                clear_draft: false,
                noforwards: false,
                update_stickersets_order: false,
                invert_media: false,
                allow_paid_floodskip: false,
                peer: tl::types::InputPeerChat { chat_id: 1 }.into(),
                reply_to: Some(reply.into()),
                message: "reply".to_owned(),
                random_id: 1,
                reply_markup: None,
                entities: None,
                schedule_date: None,
                schedule_repeat_period: None,
                send_as: None,
                quick_reply_shortcut: None,
                effect: None,
                allow_paid_stars: None,
                suggested_post: None,
                rich_message: None,
            },
            update: tl::types::UpdateShortSentMessage {
                out: true,
                id: 2,
                pts: 1,
                pts_count: 1,
                date: 1,
                media: None,
                entities: None,
                ttl_period: None,
            },
        })
        .unwrap();
    let [(tl::enums::Update::NewMessage(update), _)] = updates.as_slice() else {
        panic!("unexpected updates: {updates:?}")
    };
    let tl::enums::Message::Message(message) = &update.message else {
        panic!("unexpected message: {:?}", update.message)
    };
    match &message.reply_to {
        Some(tl::enums::MessageReplyHeader::Header(header)) => header.clone(),
        other => panic!("unexpected header: {other:?}"),
    }
}

#[test]
fn test_sent_replies_keep_what_they_reply_to() {
    let plain = tl::types::InputReplyToMessage {
        reply_to_msg_id: 1,
        top_msg_id: None,
        reply_to_peer_id: None,
        quote_text: None,
        quote_entities: None,
        quote_offset: None,
        monoforum_peer_id: None,
        todo_item_id: None,
        poll_option: None,
        quote_rich: None,
    };
    let header = sent_reply_header(plain.clone());
    assert_eq!(header.reply_to_msg_id, Some(1));
    assert!(!header.quote);

    // The offset is optional.
    let header = sent_reply_header(tl::types::InputReplyToMessage {
        quote_text: Some("quote".to_owned()),
        ..plain.clone()
    });
    assert!(header.quote);
    assert_eq!(header.quote_text.as_deref(), Some("quote"));
    assert_eq!(header.quote_offset, None);

    let rich = Some(vec![tl::enums::RichText::TextEmpty]);
    let header = sent_reply_header(tl::types::InputReplyToMessage {
        quote_rich: rich.clone(),
        ..plain.clone()
    });
    assert!(header.quote);
    assert_eq!(header.quote_rich, rich);

    let header = sent_reply_header(tl::types::InputReplyToMessage {
        todo_item_id: Some(3),
        poll_option: Some(vec![4]),
        ..plain
    });
    assert!(!header.quote);
    assert_eq!(header.todo_item_id, Some(3));
    assert_eq!(header.poll_option, Some(vec![4]));
}
