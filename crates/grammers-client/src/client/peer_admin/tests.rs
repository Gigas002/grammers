use super::*;

#[test]
fn exported_invite_and_importer_conversions() {
    let inv = ExportedInviteInfo::from_raw(
        tl::types::ChatInviteExported {
            revoked: false,
            permanent: true,
            request_needed: true,
            link: "https://t.me/+abcdef".into(),
            admin_id: 77,
            date: 1_700_000_000,
            start_date: None,
            expire_date: Some(1_700_086_400),
            usage_limit: Some(10),
            usage: Some(3),
            requested: Some(2),
            subscription_expired: None,
            title: Some("Team".into()),
            subscription_pricing: None,
        }
        .into(),
    )
    .unwrap();
    assert_eq!(inv.link, "https://t.me/+abcdef");
    assert_eq!(inv.title.as_deref(), Some("Team"));
    assert!(inv.permanent);
    assert!(inv.request_needed);
    assert_eq!(inv.usage, Some(3));
    assert_eq!(inv.requested, Some(2));

    assert!(
        ExportedInviteInfo::from_raw(tl::enums::ExportedChatInvite::ChatInvitePublicJoinRequests)
            .is_none()
    );

    let imp = ChatInviteImporterInfo::from(tl::enums::ChatInviteImporter::Importer(
        tl::types::ChatInviteImporter {
            requested: true,
            via_chatlist: false,
            user_id: 99,
            date: 1_700_000_500,
            about: Some("hi".into()),
            approved_by: Some(77),
        },
    ));
    assert_eq!(imp.user_id, 99);
    assert!(imp.requested);
    assert_eq!(imp.approved_by, Some(77));
}
