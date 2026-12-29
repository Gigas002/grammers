// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in 1:1 VoIP and group/conference call signaling wrappers (`phone.*`).
//!
//! This module wraps Telegram's MTProto call signaling RPCs (including
//! `tde2e` group-call blockchain block fetching and join payloads) without
//! pulling in any WebRTC, audio/video codec, or C++ dependencies.

#![cfg(feature = "calls")]

use std::fmt;

use grammers_mtsender::InvocationError;
use grammers_session::types::{PeerId, PeerRef};
use grammers_tl_types as tl;

use super::Client;
use crate::utils::generate_random_id;

/// Reference to an active or pending 1:1 phone call (`InputPhoneCall`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PhoneCallRef {
    pub id: i64,
    pub access_hash: i64,
}

impl From<PhoneCallRef> for tl::enums::InputPhoneCall {
    fn from(call: PhoneCallRef) -> Self {
        tl::types::InputPhoneCall {
            id: call.id,
            access_hash: call.access_hash,
        }
        .into()
    }
}

/// Supported VoIP protocol capabilities exchanged during 1:1 call setup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallProtocol {
    pub udp_p2p: bool,
    pub udp_reflector: bool,
    pub min_layer: i32,
    pub max_layer: i32,
    pub library_versions: Vec<String>,
}

impl From<tl::enums::PhoneCallProtocol> for CallProtocol {
    fn from(raw: tl::enums::PhoneCallProtocol) -> Self {
        match raw {
            tl::enums::PhoneCallProtocol::Protocol(p) => Self {
                udp_p2p: p.udp_p2p,
                udp_reflector: p.udp_reflector,
                min_layer: p.min_layer,
                max_layer: p.max_layer,
                library_versions: p.library_versions,
            },
        }
    }
}

impl From<CallProtocol> for tl::enums::PhoneCallProtocol {
    fn from(p: CallProtocol) -> Self {
        tl::types::PhoneCallProtocol {
            udp_p2p: p.udp_p2p,
            udp_reflector: p.udp_reflector,
            min_layer: p.min_layer,
            max_layer: p.max_layer,
            library_versions: p.library_versions,
        }
        .into()
    }
}

/// Reason a 1:1 call ended (`PhoneCallDiscardReason`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallDiscardReason {
    Missed,
    Disconnect,
    Hangup,
    Busy,
    MigrateConferenceCall { slug: String },
}

impl From<tl::enums::PhoneCallDiscardReason> for CallDiscardReason {
    fn from(raw: tl::enums::PhoneCallDiscardReason) -> Self {
        match raw {
            tl::enums::PhoneCallDiscardReason::Missed => Self::Missed,
            tl::enums::PhoneCallDiscardReason::Disconnect => Self::Disconnect,
            tl::enums::PhoneCallDiscardReason::Hangup => Self::Hangup,
            tl::enums::PhoneCallDiscardReason::Busy => Self::Busy,
            tl::enums::PhoneCallDiscardReason::MigrateConferenceCall(m) => {
                Self::MigrateConferenceCall { slug: m.slug }
            }
        }
    }
}

impl From<CallDiscardReason> for tl::enums::PhoneCallDiscardReason {
    fn from(reason: CallDiscardReason) -> Self {
        match reason {
            CallDiscardReason::Missed => Self::Missed,
            CallDiscardReason::Disconnect => Self::Disconnect,
            CallDiscardReason::Hangup => Self::Hangup,
            CallDiscardReason::Busy => Self::Busy,
            CallDiscardReason::MigrateConferenceCall { slug } => {
                tl::types::PhoneCallDiscardReasonMigrateConferenceCall { slug }.into()
            }
        }
    }
}

/// Details of an established 1:1 call (`PhoneCall::Call`).
#[derive(Clone, Debug, PartialEq)]
pub struct ActivePhoneCall {
    pub id: i64,
    pub access_hash: i64,
    pub date: i32,
    pub start_date: i32,
    pub admin_id: i64,
    pub participant_id: i64,
    pub video: bool,
    pub p2p_allowed: bool,
    pub conference_supported: bool,
    pub g_a_or_b: Vec<u8>,
    pub key_fingerprint: i64,
    pub protocol: CallProtocol,
    pub connections: Vec<tl::enums::PhoneConnection>,
    pub custom_parameters: Option<String>,
}

/// Decoded state of a 1:1 Telegram call (`PhoneCall`).
#[derive(Clone, Debug, PartialEq)]
pub enum PhoneCallState {
    Empty {
        id: i64,
    },
    Waiting {
        id: i64,
        access_hash: i64,
        date: i32,
        admin_id: i64,
        participant_id: i64,
        video: bool,
        receive_date: Option<i32>,
        protocol: CallProtocol,
    },
    Requested {
        id: i64,
        access_hash: i64,
        date: i32,
        admin_id: i64,
        participant_id: i64,
        video: bool,
        g_a_hash: Vec<u8>,
        protocol: CallProtocol,
    },
    Accepted {
        id: i64,
        access_hash: i64,
        date: i32,
        admin_id: i64,
        participant_id: i64,
        video: bool,
        g_b: Vec<u8>,
        protocol: CallProtocol,
    },
    Active(Box<ActivePhoneCall>),
    Discarded {
        id: i64,
        video: bool,
        need_rating: bool,
        need_debug: bool,
        reason: Option<CallDiscardReason>,
        duration: Option<i32>,
    },
}

impl PhoneCallState {
    /// Return the call ID across all variants.
    pub fn id(&self) -> i64 {
        match self {
            Self::Empty { id }
            | Self::Waiting { id, .. }
            | Self::Requested { id, .. }
            | Self::Accepted { id, .. }
            | Self::Discarded { id, .. } => *id,
            Self::Active(active) => active.id,
        }
    }

    /// Return the [`PhoneCallRef`] if this state carries an `access_hash`.
    pub fn call_ref(&self) -> Option<PhoneCallRef> {
        match self {
            Self::Waiting {
                id, access_hash, ..
            }
            | Self::Requested {
                id, access_hash, ..
            }
            | Self::Accepted {
                id, access_hash, ..
            } => Some(PhoneCallRef {
                id: *id,
                access_hash: *access_hash,
            }),
            Self::Active(active) => Some(PhoneCallRef {
                id: active.id,
                access_hash: active.access_hash,
            }),
            Self::Empty { .. } | Self::Discarded { .. } => None,
        }
    }
}

impl From<tl::enums::PhoneCall> for PhoneCallState {
    fn from(raw: tl::enums::PhoneCall) -> Self {
        match raw {
            tl::enums::PhoneCall::Empty(e) => Self::Empty { id: e.id },
            tl::enums::PhoneCall::Waiting(w) => Self::Waiting {
                id: w.id,
                access_hash: w.access_hash,
                date: w.date,
                admin_id: w.admin_id,
                participant_id: w.participant_id,
                video: w.video,
                receive_date: w.receive_date,
                protocol: w.protocol.into(),
            },
            tl::enums::PhoneCall::Requested(r) => Self::Requested {
                id: r.id,
                access_hash: r.access_hash,
                date: r.date,
                admin_id: r.admin_id,
                participant_id: r.participant_id,
                video: r.video,
                g_a_hash: r.g_a_hash,
                protocol: r.protocol.into(),
            },
            tl::enums::PhoneCall::Accepted(a) => Self::Accepted {
                id: a.id,
                access_hash: a.access_hash,
                date: a.date,
                admin_id: a.admin_id,
                participant_id: a.participant_id,
                video: a.video,
                g_b: a.g_b,
                protocol: a.protocol.into(),
            },
            tl::enums::PhoneCall::Call(c) => Self::Active(Box::new(ActivePhoneCall {
                id: c.id,
                access_hash: c.access_hash,
                date: c.date,
                start_date: c.start_date,
                admin_id: c.admin_id,
                participant_id: c.participant_id,
                video: c.video,
                p2p_allowed: c.p2p_allowed,
                conference_supported: c.conference_supported,
                g_a_or_b: c.g_a_or_b,
                key_fingerprint: c.key_fingerprint,
                protocol: c.protocol.into(),
                connections: c.connections,
                custom_parameters: c.custom_parameters.map(extract_data_json),
            })),
            tl::enums::PhoneCall::Discarded(d) => Self::Discarded {
                id: d.id,
                video: d.video,
                need_rating: d.need_rating,
                need_debug: d.need_debug,
                reason: d.reason.map(Into::into),
                duration: d.duration,
            },
        }
    }
}

/// Reference to a group or conference call (`InputGroupCall`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum GroupCallRef {
    Call { id: i64, access_hash: i64 },
    Slug(String),
    InviteMessage(i32),
}

impl From<GroupCallRef> for tl::enums::InputGroupCall {
    fn from(call: GroupCallRef) -> Self {
        match call {
            GroupCallRef::Call { id, access_hash } => {
                tl::types::InputGroupCall { id, access_hash }.into()
            }
            GroupCallRef::Slug(slug) => tl::types::InputGroupCallSlug { slug }.into(),
            GroupCallRef::InviteMessage(msg_id) => {
                tl::types::InputGroupCallInviteMessage { msg_id }.into()
            }
        }
    }
}

/// Active group or conference call metadata (`GroupCall::Call`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveGroupCall {
    pub id: i64,
    pub access_hash: i64,
    pub participants_count: i32,
    pub title: Option<String>,
    pub join_muted: bool,
    pub can_change_join_muted: bool,
    pub rtmp_stream: bool,
    pub conference: bool,
    pub creator: bool,
    pub messages_enabled: bool,
    pub schedule_date: Option<i32>,
    pub record_start_date: Option<i32>,
    pub stream_dc_id: Option<i32>,
    pub version: i32,
    pub invite_link: Option<String>,
}

/// Decoded group call state (`GroupCall`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupCallInfo {
    Active(Box<ActiveGroupCall>),
    Discarded {
        id: i64,
        access_hash: i64,
        duration: i32,
    },
}

impl GroupCallInfo {
    /// Return a [`GroupCallRef::Call`] targeting this group call.
    pub fn call_ref(&self) -> GroupCallRef {
        match self {
            Self::Active(c) => GroupCallRef::Call {
                id: c.id,
                access_hash: c.access_hash,
            },
            Self::Discarded {
                id, access_hash, ..
            } => GroupCallRef::Call {
                id: *id,
                access_hash: *access_hash,
            },
        }
    }
}

impl From<tl::enums::GroupCall> for GroupCallInfo {
    fn from(raw: tl::enums::GroupCall) -> Self {
        match raw {
            tl::enums::GroupCall::Call(c) => Self::Active(Box::new(ActiveGroupCall {
                id: c.id,
                access_hash: c.access_hash,
                participants_count: c.participants_count,
                title: c.title,
                join_muted: c.join_muted,
                can_change_join_muted: c.can_change_join_muted,
                rtmp_stream: c.rtmp_stream,
                conference: c.conference,
                creator: c.creator,
                messages_enabled: c.messages_enabled,
                schedule_date: c.schedule_date,
                record_start_date: c.record_start_date,
                stream_dc_id: c.stream_dc_id,
                version: c.version,
                invite_link: c.invite_link,
            })),
            tl::enums::GroupCall::Discarded(d) => Self::Discarded {
                id: d.id,
                access_hash: d.access_hash,
                duration: d.duration,
            },
        }
    }
}

/// Summary of one participant in a group call (`GroupCallParticipant`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupCallParticipantInfo {
    pub peer_id: PeerId,
    pub date: i32,
    pub active_date: Option<i32>,
    pub source: i32,
    pub muted: bool,
    pub left: bool,
    pub can_self_unmute: bool,
    pub muted_by_you: bool,
    pub is_self: bool,
    pub video_joined: bool,
    pub volume: Option<i32>,
    pub about: Option<String>,
    pub raise_hand_rating: Option<i64>,
}

impl From<tl::enums::GroupCallParticipant> for GroupCallParticipantInfo {
    fn from(raw: tl::enums::GroupCallParticipant) -> Self {
        match raw {
            tl::enums::GroupCallParticipant::Participant(p) => Self {
                peer_id: p.peer.into(),
                date: p.date,
                active_date: p.active_date,
                source: p.source,
                muted: p.muted,
                left: p.left,
                can_self_unmute: p.can_self_unmute,
                muted_by_you: p.muted_by_you,
                is_self: p.is_self,
                video_joined: p.video_joined,
                volume: p.volume,
                about: p.about,
                raise_hand_rating: p.raise_hand_rating,
            },
        }
    }
}

/// Full group call state plus an initial page of participants (`phone.GroupCall`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupCallDetails {
    pub call: GroupCallInfo,
    pub participants: Vec<GroupCallParticipantInfo>,
    pub participants_next_offset: String,
}

/// Paginated group call participants response (`phone.GroupParticipants`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupCallParticipantsPage {
    pub count: i32,
    pub participants: Vec<GroupCallParticipantInfo>,
    pub next_offset: String,
    pub version: i32,
}

/// Parameters for [`Client::join_group_call`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupCallJoinOptions {
    pub muted: bool,
    pub video_stopped: bool,
    pub invite_hash: Option<String>,
    /// Optional 32-byte Ed25519 public key for `tde2e`-encrypted conference calls.
    ///
    /// Only used together with `block`.
    pub public_key: Option<[u8; 32]>,
    /// Optional initial `tde2e` blockchain block adding this participant.
    ///
    /// Only used together with `public_key`.
    pub block: Option<Vec<u8>>,
    /// WebRTC SDP/ICE parameters JSON (`DataJSON`).
    pub params_json: String,
}

impl GroupCallJoinOptions {
    /// Build join options with the required WebRTC `params_json` payload.
    pub fn new(params_json: impl Into<String>) -> Self {
        Self {
            muted: false,
            video_stopped: true,
            invite_hash: None,
            public_key: None,
            block: None,
            params_json: params_json.into(),
        }
    }
}

/// Patch builder for [`Client::edit_group_call_participant`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GroupCallParticipantEdit {
    pub muted: Option<bool>,
    pub volume: Option<i32>,
    pub raise_hand: Option<bool>,
    pub video_stopped: Option<bool>,
    pub video_paused: Option<bool>,
    pub presentation_paused: Option<bool>,
}

/// RTMP ingest URL and stream key returned by [`Client::get_group_call_stream_rtmp_url`].
#[derive(Clone, PartialEq, Eq)]
pub struct GroupCallStreamRtmpUrl {
    pub url: String,
    pub key: String,
}

impl fmt::Debug for GroupCallStreamRtmpUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GroupCallStreamRtmpUrl")
            .field("url", &self.url)
            .field("key", &"<redacted>")
            .finish()
    }
}

pub(crate) fn extract_data_json(raw: tl::enums::DataJson) -> String {
    match raw {
        tl::enums::DataJson::Json(j) => j.data,
    }
}

pub(crate) fn build_join_group_call_request(
    call: GroupCallRef,
    join_as: PeerRef,
    options: GroupCallJoinOptions,
) -> tl::functions::phone::JoinGroupCall {
    // Both must be present if one is.
    let (public_key, block) = options.public_key.zip(options.block).unzip();
    tl::functions::phone::JoinGroupCall {
        muted: options.muted,
        video_stopped: options.video_stopped,
        call: call.into(),
        join_as: join_as.into(),
        invite_hash: options.invite_hash,
        public_key,
        block,
        params: tl::types::DataJson {
            data: options.params_json,
        }
        .into(),
    }
}

impl Client {
    /// Fetch the JSON VoIP configuration (`phone.getCallConfig`).
    pub async fn get_call_config(&self) -> Result<String, InvocationError> {
        let raw = self.invoke(&tl::functions::phone::GetCallConfig {}).await?;
        Ok(extract_data_json(raw))
    }

    /// Initiate an outgoing 1:1 call (`phone.requestCall`).
    pub async fn request_call(
        &self,
        user: impl Into<PeerRef>,
        g_a_hash: Vec<u8>,
        protocol: CallProtocol,
        video: bool,
    ) -> Result<PhoneCallState, InvocationError> {
        let raw = self
            .invoke(&tl::functions::phone::RequestCall {
                video,
                user_id: user.into().into(),
                random_id: generate_random_id() as i32,
                g_a_hash,
                protocol: protocol.into(),
            })
            .await?;
        let tl::enums::phone::PhoneCall::Call(call) = raw;
        Ok(call.phone_call.into())
    }

    /// Accept an incoming 1:1 call (`phone.acceptCall`).
    pub async fn accept_call(
        &self,
        call: PhoneCallRef,
        g_b: Vec<u8>,
        protocol: CallProtocol,
    ) -> Result<PhoneCallState, InvocationError> {
        let raw = self
            .invoke(&tl::functions::phone::AcceptCall {
                peer: call.into(),
                g_b,
                protocol: protocol.into(),
            })
            .await?;
        let tl::enums::phone::PhoneCall::Call(call) = raw;
        Ok(call.phone_call.into())
    }

    /// Confirm key exchange for an outgoing 1:1 call (`phone.confirmCall`).
    pub async fn confirm_call(
        &self,
        call: PhoneCallRef,
        g_a: Vec<u8>,
        key_fingerprint: i64,
        protocol: CallProtocol,
    ) -> Result<PhoneCallState, InvocationError> {
        let raw = self
            .invoke(&tl::functions::phone::ConfirmCall {
                peer: call.into(),
                g_a,
                key_fingerprint,
                protocol: protocol.into(),
            })
            .await?;
        let tl::enums::phone::PhoneCall::Call(call) = raw;
        Ok(call.phone_call.into())
    }

    /// Acknowledge receipt of an incoming 1:1 call ring (`phone.receivedCall`).
    pub async fn received_call(&self, call: PhoneCallRef) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::phone::ReceivedCall { peer: call.into() })
            .await
    }

    /// End or reject a 1:1 call (`phone.discardCall`).
    pub async fn discard_call(
        &self,
        call: PhoneCallRef,
        duration: i32,
        reason: CallDiscardReason,
        connection_id: i64,
        video: bool,
    ) -> Result<tl::enums::Updates, InvocationError> {
        self.invoke(&tl::functions::phone::DiscardCall {
            video,
            peer: call.into(),
            duration,
            reason: reason.into(),
            connection_id,
        })
        .await
    }

    /// Submit a 1..=5 quality rating for a completed 1:1 call (`phone.setCallRating`).
    pub async fn set_call_rating(
        &self,
        call: PhoneCallRef,
        rating: i32,
        comment: impl Into<String>,
        user_initiative: bool,
    ) -> Result<tl::enums::Updates, InvocationError> {
        self.invoke(&tl::functions::phone::SetCallRating {
            user_initiative,
            peer: call.into(),
            rating,
            comment: comment.into(),
        })
        .await
    }

    /// Upload VoIP debug telemetry JSON for a call (`phone.saveCallDebug`).
    pub async fn save_call_debug(
        &self,
        call: PhoneCallRef,
        debug_json: impl Into<String>,
    ) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::phone::SaveCallDebug {
            peer: call.into(),
            debug: tl::types::DataJson {
                data: debug_json.into(),
            }
            .into(),
        })
        .await
    }

    /// Send opaque WebRTC/ICE signaling bytes for a 1:1 call (`phone.sendSignalingData`).
    pub async fn send_call_signaling_data(
        &self,
        call: PhoneCallRef,
        data: Vec<u8>,
    ) -> Result<bool, InvocationError> {
        self.invoke(&tl::functions::phone::SendSignalingData {
            peer: call.into(),
            data,
        })
        .await
    }

    /// Start or schedule a group call in `peer` (`phone.createGroupCall`).
    pub async fn create_group_call(
        &self,
        peer: impl Into<PeerRef>,
        title: Option<String>,
        schedule_date: Option<i32>,
        rtmp_stream: bool,
    ) -> Result<tl::enums::Updates, InvocationError> {
        self.invoke(&tl::functions::phone::CreateGroupCall {
            rtmp_stream,
            peer: peer.into().into(),
            random_id: generate_random_id() as i32,
            title,
            schedule_date,
        })
        .await
    }

    /// Join a group or conference call (`phone.joinGroupCall`).
    pub async fn join_group_call(
        &self,
        call: GroupCallRef,
        join_as: impl Into<PeerRef>,
        options: GroupCallJoinOptions,
    ) -> Result<tl::enums::Updates, InvocationError> {
        let req = build_join_group_call_request(call, join_as.into(), options);
        self.invoke(&req).await
    }

    /// Leave an active group call (`phone.leaveGroupCall`).
    pub async fn leave_group_call(
        &self,
        call: GroupCallRef,
        source: i32,
    ) -> Result<tl::enums::Updates, InvocationError> {
        self.invoke(&tl::functions::phone::LeaveGroupCall {
            call: call.into(),
            source,
        })
        .await
    }

    /// Fetch group call metadata and its first page of participants (`phone.getGroupCall`).
    pub async fn get_group_call(
        &self,
        call: GroupCallRef,
        limit: i32,
    ) -> Result<GroupCallDetails, InvocationError> {
        let raw = self
            .invoke(&tl::functions::phone::GetGroupCall {
                call: call.into(),
                limit,
            })
            .await?;
        let tl::enums::phone::GroupCall::Call(g) = raw;
        Ok(GroupCallDetails {
            call: g.call.into(),
            participants: g.participants.into_iter().map(Into::into).collect(),
            participants_next_offset: g.participants_next_offset,
        })
    }

    /// Paginate or query specific participants in a group call (`phone.getGroupParticipants`).
    pub async fn get_group_call_participants(
        &self,
        call: GroupCallRef,
        ids: Vec<PeerRef>,
        sources: Vec<i32>,
        offset: impl Into<String>,
        limit: i32,
    ) -> Result<GroupCallParticipantsPage, InvocationError> {
        let raw = self
            .invoke(&tl::functions::phone::GetGroupParticipants {
                call: call.into(),
                ids: ids.into_iter().map(Into::into).collect(),
                sources,
                offset: offset.into(),
                limit,
            })
            .await?;
        let tl::enums::phone::GroupParticipants::Participants(p) = raw;
        Ok(GroupCallParticipantsPage {
            count: p.count,
            participants: p.participants.into_iter().map(Into::into).collect(),
            next_offset: p.next_offset,
            version: p.version,
        })
    }

    /// Invite users to an active group call (`phone.inviteToGroupCall`).
    pub async fn invite_to_group_call(
        &self,
        call: GroupCallRef,
        users: Vec<PeerRef>,
    ) -> Result<tl::enums::Updates, InvocationError> {
        self.invoke(&tl::functions::phone::InviteToGroupCall {
            call: call.into(),
            users: users.into_iter().map(Into::into).collect(),
        })
        .await
    }

    /// Terminate an active group call (`phone.discardGroupCall`).
    pub async fn discard_group_call(
        &self,
        call: GroupCallRef,
    ) -> Result<tl::enums::Updates, InvocationError> {
        self.invoke(&tl::functions::phone::DiscardGroupCall { call: call.into() })
            .await
    }

    /// Update a group call's title (`phone.editGroupCallTitle`).
    pub async fn edit_group_call_title(
        &self,
        call: GroupCallRef,
        title: impl Into<String>,
    ) -> Result<tl::enums::Updates, InvocationError> {
        self.invoke(&tl::functions::phone::EditGroupCallTitle {
            call: call.into(),
            title: title.into(),
        })
        .await
    }

    /// Edit a participant's mute/volume/hand/video state (`phone.editGroupCallParticipant`).
    pub async fn edit_group_call_participant(
        &self,
        call: GroupCallRef,
        participant: impl Into<PeerRef>,
        edit: GroupCallParticipantEdit,
    ) -> Result<tl::enums::Updates, InvocationError> {
        self.invoke(&tl::functions::phone::EditGroupCallParticipant {
            call: call.into(),
            participant: participant.into().into(),
            muted: edit.muted,
            volume: edit.volume,
            raise_hand: edit.raise_hand,
            video_stopped: edit.video_stopped,
            video_paused: edit.video_paused,
            presentation_paused: edit.presentation_paused,
        })
        .await
    }

    /// Toggle group call settings (`phone.toggleGroupCallSettings`).
    pub async fn toggle_group_call_settings(
        &self,
        call: GroupCallRef,
        join_muted: Option<bool>,
        reset_invite_hash: bool,
        messages_enabled: Option<bool>,
        send_paid_messages_stars: Option<i64>,
    ) -> Result<tl::enums::Updates, InvocationError> {
        self.invoke(&tl::functions::phone::ToggleGroupCallSettings {
            reset_invite_hash,
            call: call.into(),
            join_muted,
            messages_enabled,
            send_paid_messages_stars,
        })
        .await
    }

    /// Start or stop recording a group call (`phone.toggleGroupCallRecord`).
    pub async fn toggle_group_call_record(
        &self,
        call: GroupCallRef,
        start: bool,
        video: bool,
        title: Option<String>,
        video_portrait: Option<bool>,
    ) -> Result<tl::enums::Updates, InvocationError> {
        self.invoke(&tl::functions::phone::ToggleGroupCallRecord {
            start,
            video,
            call: call.into(),
            title,
            video_portrait,
        })
        .await
    }

    /// Export an invite link for a group call (`phone.exportGroupCallInvite`).
    pub async fn export_group_call_invite(
        &self,
        call: GroupCallRef,
        can_self_unmute: bool,
    ) -> Result<String, InvocationError> {
        let raw = self
            .invoke(&tl::functions::phone::ExportGroupCallInvite {
                can_self_unmute,
                call: call.into(),
            })
            .await?;
        let tl::enums::phone::ExportedGroupCallInvite::Invite(i) = raw;
        Ok(i.link)
    }

    /// Check which audio/video SSRCs are still active (`phone.checkGroupCall`).
    pub async fn check_group_call(
        &self,
        call: GroupCallRef,
        sources: Vec<i32>,
    ) -> Result<Vec<i32>, InvocationError> {
        self.invoke(&tl::functions::phone::CheckGroupCall {
            call: call.into(),
            sources,
        })
        .await
    }

    /// Fetch (or revoke) the RTMP ingest URL and stream key (`phone.getGroupCallStreamRtmpUrl`).
    pub async fn get_group_call_stream_rtmp_url(
        &self,
        peer: impl Into<PeerRef>,
        live_story: bool,
        revoke: bool,
    ) -> Result<GroupCallStreamRtmpUrl, InvocationError> {
        let raw = self
            .invoke(&tl::functions::phone::GetGroupCallStreamRtmpUrl {
                live_story,
                peer: peer.into().into(),
                revoke,
            })
            .await?;
        let tl::enums::phone::GroupCallStreamRtmpUrl::Url(u) = raw;
        Ok(GroupCallStreamRtmpUrl {
            url: u.url,
            key: u.key,
        })
    }

    /// Fetch `tde2e` group-call blockchain blocks (`phone.getGroupCallChainBlocks`).
    pub async fn get_group_call_chain_blocks(
        &self,
        call: GroupCallRef,
        sub_chain_id: i32,
        offset: i32,
        limit: i32,
    ) -> Result<tl::enums::Updates, InvocationError> {
        self.invoke(&tl::functions::phone::GetGroupCallChainBlocks {
            call: call.into(),
            sub_chain_id,
            offset,
            limit,
        })
        .await
    }
}

#[cfg(test)]
mod tests;
