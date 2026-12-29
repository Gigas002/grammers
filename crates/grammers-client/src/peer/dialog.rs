// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use grammers_session::types::{PeerId, PeerRef};
use grammers_tl_types as tl;
use tracing::warn;

use super::{Peer, PeerMap};
use crate::Client;
use crate::message::Message;
use crate::utils::peer_from_message;

/// An entry in the list of "chats".
///
/// All conversations with history, even if the history has been cleared,
/// as long as the dialog itself has not been deleted, are present as dialogs.
///
/// Bot accounts do not have dialogs per-se and thus cannot fetch them.
///
/// Dialogs of users continue to exist even if the user has deleted their account.
/// The same is true for small group chats, but not of large group chats and channels.
#[derive(Debug, Clone)]
pub struct Dialog {
    pub raw: tl::enums::Dialog,
    pub peer: Peer,
    pub last_message: Option<Message>,
}

impl Dialog {
    /// Returns `None` if there's no information about the peer.
    pub(crate) fn new(
        client: &Client,
        dialog: tl::enums::Dialog,
        messages: &mut Vec<tl::enums::Message>,
        peers: PeerMap,
    ) -> Option<Self> {
        // TODO helper utils (ext trait?) to extract data from dialogs or messages
        let peer_id = match dialog {
            tl::enums::Dialog::Dialog(ref dialog) => dialog.peer.clone().into(),
            tl::enums::Dialog::Folder(ref dialog) => dialog.peer.clone().into(),
            tl::enums::Dialog::Community(ref dialog) => {
                PeerId::channel_unchecked(dialog.community_id)
            }
        };

        let Some(peer) = peers.get(peer_id).cloned() else {
            warn!(?peer_id, "skipping dialog with an unknown peer");
            return None;
        };

        let message = messages
            .iter()
            .position(|m| peer_from_message(m).is_some_and(|p| PeerId::from(p) == peer_id))
            .map(|i| messages.swap_remove(i));

        Some(Self {
            last_message: message.map(|m| {
                Message::from_raw(
                    client,
                    m,
                    Some(PeerRef {
                        id: peer.id(),
                        auth: peer.auth().unwrap_or_default(),
                    }),
                    peers.handle(),
                )
            }),
            peer,
            raw: dialog,
        })
    }

    /// The [`Self::peer`]'s identifier.
    pub fn peer_id(&self) -> PeerId {
        self.peer.id()
    }

    /// Cached reference to the [`Self::peer`].
    pub fn peer_ref(&self) -> PeerRef {
        PeerRef {
            id: self.peer.id(),
            auth: self.peer.auth().unwrap_or_default(),
        }
    }

    /// The message that was written in this chat, but not sent yet.
    #[cfg(feature = "drafts")]
    pub fn draft(&self) -> Option<crate::message::Draft> {
        match &self.raw {
            tl::enums::Dialog::Dialog(dialog) => {
                crate::message::Draft::from_raw(dialog.draft.clone()?)
            }
            _ => None,
        }
    }

    /// The peer represented by this dialog.
    pub fn peer(&self) -> &Peer {
        &self.peer
    }
}
