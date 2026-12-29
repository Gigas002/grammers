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
