use super::*;

#[test]
fn bot_commands_and_callback_answer_conversions() {
    let info: tl::enums::BotInfo = tl::types::BotInfo {
        has_preview_medias: false,
        user_id: Some(123),
        description: Some("Helper bot".into()),
        description_photo: None,
        description_document: None,
        commands: Some(vec![
            tl::types::BotCommand {
                ephemeral: false,
                command: "start".into(),
                description: "Start the bot".into(),
            }
            .into(),
        ]),
        menu_button: None,
        privacy_policy_url: None,
        app_settings: None,
        verifier_settings: None,
    }
    .into();

    let cmds = extract_bot_commands(&info);
    assert_eq!(
        cmds,
        vec![BotCommandInfo {
            command: "start".into(),
            description: "Start the bot".into(),
            ephemeral: false,
        }]
    );

    let answer = BotCallbackAnswerInfo::from(tl::enums::messages::BotCallbackAnswer::Answer(
        tl::types::messages::BotCallbackAnswer {
            alert: true,
            has_url: false,
            native_ui: false,
            message: Some("Done!".into()),
            url: None,
            cache_time: 10,
        },
    ));
    assert!(answer.alert);
    assert_eq!(answer.message.as_deref(), Some("Done!"));
    assert_eq!(answer.cache_time, 10);
}
