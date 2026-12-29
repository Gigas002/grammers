// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Where chats are in the list: the archive, pinned chats, and the chats of a folder.

use grammers_mtsender::InvocationError;
use grammers_session::types::{PeerId, PeerInfo, PeerRef};
use grammers_tl_types as tl;

use super::DialogFolder;
use crate::Client;

#[cfg(test)]
mod tests;

/// How Telegram calls the lists that aren't folders of the user.
const MAIN: i32 = 0;
const ARCHIVE: i32 = 1;

/// One of the lists where chats are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatList {
    /// The chats that aren't in the archive.
    Main,
    /// The archived chats.
    Archive,
    /// The folder with this [`DialogFolder::id`].
    Folder(i32),
}

/// Who a peer in a folder is, or `None` if it's nobody.
fn id(peer: &tl::enums::InputPeer) -> Option<PeerId> {
    match peer {
        tl::enums::InputPeer::Empty => None,
        peer => Some(PeerRef::from(peer).id),
    }
}

fn remove(peers: &mut Vec<tl::enums::InputPeer>, removed: &[tl::enums::InputPeer]) {
    peers.retain(|peer| !removed.iter().any(|removed| id(removed) == id(peer)));
}

impl DialogFolder {
    /// Whether the chat was added to the folder, and isn't only there because of its kind.
    fn has(&self, peer: &tl::enums::InputPeer) -> bool {
        let mut peers = self.pinned_peers.iter().chain(&self.include_peers);
        peers.any(|other| id(other) == id(peer))
    }

    fn is_pinned(&self, peer: &tl::enums::InputPeer) -> bool {
        self.pinned_peers.iter().any(|other| id(other) == id(peer))
    }

    fn include(&mut self, peer: tl::enums::InputPeer) {
        if !self.has(&peer) {
            remove(&mut self.exclude_peers, std::slice::from_ref(&peer));
            self.include_peers.push(peer);
        }
    }

    /// Those that aren't pinned anymore stay in the folder.
    fn set_pinned(&mut self, peers: Vec<tl::enums::InputPeer>) {
        let mut unpinned = std::mem::replace(&mut self.pinned_peers, peers);
        for others in [
            &mut unpinned,
            &mut self.include_peers,
            &mut self.exclude_peers,
        ] {
            remove(others, &self.pinned_peers);
        }
        self.include_peers.append(&mut unpinned);
    }
}

impl Client {
    /// Moves a chat to the main list or to the archive, or adds it to a folder.
    ///
    /// Nothing happens if it's already there.
    ///
    /// # Examples
    ///
    /// ```
    /// # async fn f(peer: grammers_session::types::PeerRef, client: grammers_client::Client) -> Result<(), Box<dyn std::error::Error>> {
    /// use grammers_client::client::ChatList;
    ///
    /// client.add_to_chat_list(peer, ChatList::Archive).await?;
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// If the folder doesn't exist, or if a request fails.
    pub async fn add_to_chat_list<P: Into<PeerRef>>(
        &self,
        peer: P,
        list: ChatList,
    ) -> Result<(), InvocationError> {
        let peer = peer.into();
        let folder_id = match list {
            ChatList::Main => MAIN,
            ChatList::Archive => ARCHIVE,
            ChatList::Folder(id) => {
                return self
                    .edit_folder(id, vec![peer], |folder, peers| {
                        peers.into_iter().for_each(|peer| folder.include(peer));
                    })
                    .await;
            }
        };
        let peer = peer.into();
        self.invoke(&tl::functions::folders::EditPeerFolders {
            folder_peers: vec![tl::types::InputFolderPeer { peer, folder_id }.into()],
        })
        .await
        .map(drop)
    }

    /// Pins a chat at the top of a list, or unpins it.
    ///
    /// In a folder, a chat that isn't pinned anymore is still there, and one that wasn't there is
    /// added.
    ///
    /// # Errors
    ///
    /// If the folder doesn't exist, or if a request fails, for example because there are too many
    /// pinned chats.
    pub async fn set_pinned<P: Into<PeerRef>>(
        &self,
        peer: P,
        list: ChatList,
        pinned: bool,
    ) -> Result<(), InvocationError> {
        let peer = peer.into();
        if let ChatList::Folder(id) = list {
            return self
                .edit_folder(id, vec![peer], |folder, mut peers| {
                    let is_pinned = peers.iter().any(|peer| folder.is_pinned(peer));
                    if is_pinned != pinned {
                        let mut others = folder.pinned_peers.clone();
                        if pinned {
                            peers.append(&mut others);
                        } else {
                            remove(&mut others, &peers);
                            peers = others;
                        }
                        folder.set_pinned(peers);
                    }
                })
                .await;
        }
        let peer = peer.into();
        self.invoke(&tl::functions::messages::ToggleDialogPin {
            pinned,
            peer: tl::types::InputDialogPeer { peer }.into(),
        })
        .await
        .map(drop)
    }

    /// Pins only these chats in a list, in the same order.
    ///
    /// # Errors
    ///
    /// If the folder doesn't exist, or if a request fails, for example because there are too many
    /// chats.
    pub async fn set_pinned_chats(
        &self,
        list: ChatList,
        peers: Vec<PeerRef>,
    ) -> Result<(), InvocationError> {
        let folder_id = match list {
            ChatList::Main => MAIN,
            ChatList::Archive => ARCHIVE,
            ChatList::Folder(id) => {
                return self
                    .edit_folder(id, peers, |folder, peers| folder.set_pinned(peers))
                    .await;
            }
        };
        let order = peers
            .into_iter()
            .map(|peer| tl::types::InputDialogPeer { peer: peer.into() }.into())
            .collect();
        self.invoke(&tl::functions::messages::ReorderPinnedDialogs {
            // The ones that aren't here are unpinned, instead of leaving them after these.
            force: true,
            folder_id,
            order,
        })
        .await
        .map(drop)
    }

    /// Shows a chat as unread even if it has no new messages, or stops showing it so.
    ///
    /// # Errors
    ///
    /// If the request fails.
    pub async fn set_marked_as_unread<P: Into<PeerRef>>(
        &self,
        peer: P,
        unread: bool,
    ) -> Result<(), InvocationError> {
        let peer = peer.into().into();
        self.invoke(&tl::functions::messages::MarkDialogUnread {
            unread,
            parent_peer: None,
            peer: tl::types::InputDialogPeer { peer }.into(),
        })
        .await
        .map(drop)
    }

    /// Changes the chats of a folder with the given function, unless it changes nothing.
    async fn edit_folder(
        &self,
        id: i32,
        peers: Vec<PeerRef>,
        edit: impl FnOnce(&mut DialogFolder, Vec<tl::enums::InputPeer>),
    ) -> Result<(), InvocationError> {
        let folders = self.dialog_folders().await?;
        let Some(mut folder) = folders.into_iter().find(|folder| folder.id == id) else {
            return Err(InvocationError::Dropped("the folder doesn't exist"));
        };

        // You can be in a folder with or without your identifier.
        let own_id = match self.0.session.peer(PeerId::self_user()).await? {
            Some(PeerInfo::User { id, .. }) => Some(id),
            _ => None,
        };
        let normalize = |peer: tl::enums::InputPeer| match peer {
            tl::enums::InputPeer::User(user) if Some(user.user_id) == own_id => {
                tl::enums::InputPeer::PeerSelf
            }
            peer => peer,
        };
        for peers in [
            &mut folder.pinned_peers,
            &mut folder.include_peers,
            &mut folder.exclude_peers,
        ] {
            *peers = std::mem::take(peers).into_iter().map(normalize).collect();
        }
        let peers = peers.into_iter().map(|peer| normalize(peer.into()));

        let before = folder.clone();
        edit(&mut folder, peers.collect());
        if folder != before {
            self.update_dialog_folder(folder).await?;
        }
        Ok(())
    }
}
