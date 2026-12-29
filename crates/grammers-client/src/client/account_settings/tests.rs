use super::*;

#[test]
fn privacy_keys_and_rules_roundtrip() {
    let keys = [
        PrivacyKey::StatusTimestamp,
        PrivacyKey::ChatInvite,
        PrivacyKey::PhoneCall,
        PrivacyKey::PhoneP2P,
        PrivacyKey::Forwards,
        PrivacyKey::ProfilePhoto,
        PrivacyKey::PhoneNumber,
        PrivacyKey::AddedByPhone,
        PrivacyKey::VoiceMessages,
        PrivacyKey::About,
        PrivacyKey::Birthday,
        PrivacyKey::StarGiftsAutoSave,
        PrivacyKey::NoPaidMessages,
        PrivacyKey::SavedMusic,
    ];
    for key in keys {
        let _: tl::enums::InputPrivacyKey = key.into();
    }

    let raw_rules: Vec<tl::enums::PrivacyRule> = vec![
        tl::enums::PrivacyRule::PrivacyValueAllowContacts,
        tl::enums::PrivacyRule::PrivacyValueAllowAll,
        tl::types::PrivacyValueAllowUsers { users: vec![1, 2] }.into(),
        tl::enums::PrivacyRule::PrivacyValueDisallowContacts,
        tl::enums::PrivacyRule::PrivacyValueDisallowAll,
        tl::types::PrivacyValueDisallowUsers { users: vec![3] }.into(),
        tl::types::PrivacyValueAllowChatParticipants { chats: vec![10] }.into(),
        tl::types::PrivacyValueDisallowChatParticipants { chats: vec![20] }.into(),
        tl::enums::PrivacyRule::PrivacyValueAllowCloseFriends,
        tl::enums::PrivacyRule::PrivacyValueAllowPremium,
        tl::enums::PrivacyRule::PrivacyValueAllowBots,
        tl::enums::PrivacyRule::PrivacyValueDisallowBots,
    ];
    let decoded: Vec<PrivacyRule> = raw_rules.into_iter().map(Into::into).collect();
    assert_eq!(decoded.len(), 12);
    assert_eq!(decoded[2], PrivacyRule::AllowUsers(vec![1, 2]));
    assert_eq!(decoded[7], PrivacyRule::DisallowChatParticipants(vec![20]));
}

#[test]
fn global_privacy_and_notify_settings_roundtrip() {
    let cfg = GlobalPrivacyConfig {
        archive_and_mute_new_noncontact_peers: true,
        keep_archived_unmuted: false,
        keep_archived_folders: true,
        hide_read_marks: true,
        new_noncontact_peers_require_premium: false,
        display_gifts_button: true,
        noncontact_peers_paid_stars: Some(50),
        disallowed_gifts: Some(
            tl::types::DisallowedGiftsSettings {
                disallow_unlimited_stargifts: true,
                disallow_limited_stargifts: false,
                disallow_unique_stargifts: true,
                disallow_premium_gifts: false,
                disallow_stargifts_from_channels: true,
            }
            .into(),
        ),
    };
    let raw: tl::enums::GlobalPrivacySettings = cfg.clone().into();
    assert_eq!(GlobalPrivacyConfig::from(raw), cfg);

    let notify = NotifySettings {
        show_previews: Some(false),
        silent: Some(true),
        mute_until: Some(i32::MAX),
        stories_muted: Some(true),
        stories_hide_sender: Some(false),
        sound: Some(NotificationSound::Saved(1)),
        stories_sound: None,
    };
    let raw_input: tl::enums::InputPeerNotifySettings = notify.into();
    let tl::enums::InputPeerNotifySettings::Settings(s) = raw_input;
    assert_eq!(s.show_previews, Some(false));
    assert_eq!(s.silent, Some(true));
    assert_eq!(s.mute_until, Some(i32::MAX));
    assert_eq!(s.stories_muted, Some(true));
    assert_eq!(s.stories_hide_sender, Some(false));
}

#[test]
fn report_outcome_conversions() {
    let choose = ReportOutcome::from(tl::enums::ReportResult::ChooseOption(
        tl::types::ReportResultChooseOption {
            title: "Select reason".into(),
            options: vec![
                tl::types::MessageReportOption {
                    text: "Spam".into(),
                    option: vec![1, 2],
                }
                .into(),
            ],
        },
    ));
    assert_eq!(
        choose,
        ReportOutcome::ChooseOption {
            title: "Select reason".into(),
            options: vec![ReportOption {
                text: "Spam".into(),
                option: vec![1, 2],
            }],
        }
    );

    let comment = ReportOutcome::from(tl::enums::ReportResult::AddComment(
        tl::types::ReportResultAddComment {
            optional: true,
            option: vec![9],
        },
    ));
    assert_eq!(
        comment,
        ReportOutcome::AddComment {
            optional: true,
            option: vec![9],
        }
    );

    assert_eq!(
        ReportOutcome::from(tl::enums::ReportResult::Reported),
        ReportOutcome::Reported
    );
}
