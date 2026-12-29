// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::sync::{Arc, Mutex};

use grammers_tl_types::{Deserializable, Serializable};

use super::*;
use crate::test_server::{self, SELF_ID};

fn user(id: i64) -> tl::enums::InputPeer {
    PeerId::user_unchecked(id).to_ambient_ref().into()
}

fn users(ids: &[i64]) -> Vec<tl::enums::InputPeer> {
    ids.iter().copied().map(user).collect()
}

fn refs(ids: &[i64]) -> Vec<PeerRef> {
    let refs = ids.iter();
    refs.map(|&id| PeerId::user_unchecked(id).to_ambient_ref())
        .collect()
}

fn folder() -> DialogFolder {
    DialogFolder {
        id: 5,
        title: "Work".to_owned(),
        groups: true,
        pinned_peers: users(&[1, 2]),
        include_peers: vec![user(3), tl::enums::InputPeer::Empty, user(SELF_ID)],
        exclude_peers: users(&[4]),
        ..Default::default()
    }
}

/// A client with a folder, and what it was changed to each time.
async fn client() -> (Client, Arc<Mutex<Vec<DialogFolder>>>) {
    let changes = Arc::new(Mutex::new(Vec::new()));
    let received = Arc::clone(&changes);
    let client = test_server::client(move |_, request| {
        if let Ok(request) = tl::functions::messages::UpdateDialogFilter::from_boxed_bytes(request)
        {
            assert_eq!(request.id, 5);
            let folder = DialogFolder::from_raw(request.filter.unwrap()).unwrap();
            received.lock().unwrap().push(folder);
            return Ok(true.to_bytes());
        }
        tl::functions::messages::GetDialogFilters::from_boxed_bytes(request).unwrap();
        let filters = tl::types::messages::DialogFilters {
            tags_enabled: false,
            filters: vec![tl::enums::DialogFilter::Default, folder().into_raw()],
        };
        Ok(tl::enums::messages::DialogFilters::from(filters).to_bytes())
    })
    .await;
    (client, changes)
}

/// The identifiers of the pinned, included and excluded chats, where 0 is oneself.
fn chats(folder: &DialogFolder) -> [Vec<i64>; 3] {
    [
        &folder.pinned_peers,
        &folder.include_peers,
        &folder.exclude_peers,
    ]
    .map(|peers| {
        let ids = peers.iter().filter_map(id);
        ids.map(|id| id.bare_id().unwrap_or(0)).collect()
    })
}

#[tokio::test]
async fn chats_are_added_to_folders() {
    let (client, changes) = client().await;
    let list = ChatList::Folder(5);
    // Those that already are there change nothing, also under another name.
    for peer in refs(&[1, 3, SELF_ID]) {
        client.add_to_chat_list(peer, list).await.unwrap();
    }
    let me = PeerId::self_user().to_ambient_ref();
    client.add_to_chat_list(me, list).await.unwrap();
    assert!(changes.lock().unwrap().is_empty());

    let missing = client
        .add_to_chat_list(refs(&[1])[0], ChatList::Folder(6))
        .await;
    assert!(matches!(missing, Err(InvocationError::Dropped(_))));

    for peer in refs(&[4, 6]) {
        client.add_to_chat_list(peer, list).await.unwrap();
    }
    let changes = changes.lock().unwrap();
    assert_eq!(chats(&changes[0]), [vec![1, 2], vec![3, 0, 4], vec![]]);
    assert_eq!(chats(&changes[1]), [vec![1, 2], vec![3, 0, 6], vec![4]]);
    // The rest is the same.
    assert!(
        changes
            .iter()
            .all(|folder| folder.groups && folder.title == "Work")
    );
}

#[tokio::test]
async fn chats_are_pinned_in_folders() {
    let (client, changes) = client().await;
    let list = ChatList::Folder(5);
    client.set_pinned(refs(&[1])[0], list, true).await.unwrap();
    client.set_pinned(refs(&[3])[0], list, false).await.unwrap();
    client.set_pinned_chats(list, refs(&[1, 2])).await.unwrap();
    assert!(changes.lock().unwrap().is_empty());

    client.set_pinned(refs(&[3])[0], list, true).await.unwrap();
    client.set_pinned(refs(&[4])[0], list, true).await.unwrap();
    client.set_pinned(refs(&[1])[0], list, false).await.unwrap();
    client.set_pinned_chats(list, refs(&[4, 2])).await.unwrap();
    client.set_pinned_chats(list, vec![]).await.unwrap();

    let changes = changes.lock().unwrap();
    let changes: Vec<_> = changes.iter().map(chats).collect();
    let expected = [
        [vec![3, 1, 2], vec![0], vec![4]],
        [vec![4, 1, 2], vec![3, 0], vec![]],
        [vec![2], vec![3, 0, 1], vec![4]],
        [vec![4, 2], vec![3, 0, 1], vec![]],
        [vec![], vec![3, 0, 1, 2], vec![4]],
    ];
    assert_eq!(changes, expected);
}

#[tokio::test]
async fn chats_are_arranged_outside_of_folders() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let received = Arc::clone(&requests);
    let client = test_server::client(move |_, request| {
        let mut requests = received.lock().unwrap();
        if let Ok(request) = tl::functions::folders::EditPeerFolders::from_boxed_bytes(request) {
            let [tl::enums::InputFolderPeer::Peer(peer)] = request.folder_peers.as_slice() else {
                panic!("unexpected peers: {request:?}")
            };
            requests.push(format!("folder {}", peer.folder_id));
            return Ok(tl::enums::Updates::TooLong.to_bytes());
        }
        requests.push(
            if let Ok(request) = tl::functions::messages::ToggleDialogPin::from_boxed_bytes(request)
            {
                format!("pinned {}", request.pinned)
            } else if let Ok(request) =
                tl::functions::messages::MarkDialogUnread::from_boxed_bytes(request)
            {
                format!("unread {}", request.unread)
            } else {
                let request =
                    tl::functions::messages::ReorderPinnedDialogs::from_boxed_bytes(request)
                        .unwrap();
                assert!(request.force);
                format!("{} pinned in {}", request.order.len(), request.folder_id)
            },
        );
        Ok(true.to_bytes())
    })
    .await;

    let peer = refs(&[1])[0];
    client
        .add_to_chat_list(peer, ChatList::Archive)
        .await
        .unwrap();
    client.add_to_chat_list(peer, ChatList::Main).await.unwrap();
    client.set_pinned(peer, ChatList::Main, true).await.unwrap();
    client
        .set_pinned(peer, ChatList::Archive, false)
        .await
        .unwrap();
    client
        .set_pinned_chats(ChatList::Archive, refs(&[1, 2]))
        .await
        .unwrap();
    client
        .set_pinned_chats(ChatList::Main, vec![])
        .await
        .unwrap();
    client.set_marked_as_unread(peer, true).await.unwrap();
    client.set_marked_as_unread(peer, false).await.unwrap();
    let expected = [
        "folder 1",
        "folder 0",
        "pinned true",
        "pinned false",
        "2 pinned in 1",
        "0 pinned in 0",
        "unread true",
        "unread false",
    ];
    assert_eq!(*requests.lock().unwrap(), expected);
}
