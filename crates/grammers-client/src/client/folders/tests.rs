use super::*;

#[test]
fn dialog_folder_roundtrips_regular_and_chatlist() {
    let regular = DialogFolder {
        id: 2,
        title: "Work".into(),
        emoticon: Some("💼".into()),
        color: Some(3),
        is_chatlist: false,
        contacts: true,
        groups: true,
        exclude_muted: true,
        ..Default::default()
    };
    let raw = regular.clone().into_raw();
    assert_eq!(DialogFolder::from_raw(raw), Some(regular));

    let chatlist = DialogFolder {
        id: 5,
        title: "Shared".into(),
        emoticon: None,
        color: None,
        is_chatlist: true,
        ..Default::default()
    };
    let raw_cl = chatlist.clone().into_raw();
    assert_eq!(DialogFolder::from_raw(raw_cl), Some(chatlist));

    assert_eq!(
        DialogFolder::from_raw(tl::enums::DialogFilter::Default),
        None
    );
}

#[test]
fn renaming_a_folder_keeps_everything_else() {
    let title: tl::enums::TextWithEntities = tl::types::TextWithEntities {
        text: "Work".into(),
        entities: vec![
            tl::types::MessageEntityCustomEmoji {
                offset: 0,
                length: 4,
                document_id: 1,
            }
            .into(),
        ],
    }
    .into();
    let chatlist: tl::enums::DialogFilter = tl::types::DialogFilterChatlist {
        has_my_invites: true,
        title_noanimate: true,
        id: 5,
        title: title.clone(),
        emoticon: None,
        color: None,
        pinned_peers: vec![],
        include_peers: vec![],
    }
    .into();
    let regular: tl::enums::DialogFilter = tl::types::DialogFilter {
        contacts: false,
        non_contacts: false,
        groups: false,
        broadcasts: false,
        bots: false,
        exclude_muted: false,
        exclude_read: false,
        exclude_archived: false,
        title_noanimate: true,
        id: 6,
        title,
        emoticon: None,
        color: None,
        pinned_peers: vec![],
        include_peers: vec![],
        exclude_peers: vec![],
    }
    .into();
    for raw in [chatlist, regular] {
        let folder = DialogFolder::from_raw(raw.clone()).unwrap();
        assert_eq!(folder.into_raw(), raw);
    }
}
