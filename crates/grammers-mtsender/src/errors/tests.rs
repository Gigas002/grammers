use super::*;

#[test]
fn check_rpc_error_parsing() {
    assert_eq!(
        RpcError::from(tl::types::RpcError {
            error_code: 400,
            error_message: "CHAT_INVALID".into(),
        }),
        RpcError {
            code: 400,
            name: "CHAT_INVALID".into(),
            value: None,
            caused_by: None,
        }
    );
}

// The first digits were taken as the value even if they were part of a word, so the wait of this
// error was 2 seconds, and its name changed with the time left.
#[test]
fn rpc_error_values_are_whole_words() {
    for (message, name, value) in [
        ("2FA_CONFIRM_WAIT_300", "2FA_CONFIRM_WAIT", Some(300)),
        ("FLOOD_WAIT_31", "FLOOD_WAIT", Some(31)),
        ("FILE_PART_12_MISSING", "FILE_PART_MISSING", Some(12)),
        (
            "PREVIOUS_CHAT_IMPORT_ACTIVE_WAIT_5MIN",
            "PREVIOUS_CHAT_IMPORT_ACTIVE_WAIT_5MIN",
            None,
        ),
        ("FLOOD_WAIT_99999999999", "FLOOD_WAIT_99999999999", None),
        ("CHAT__INVALID", "CHAT__INVALID", None),
        ("", "", None),
    ] {
        let error = RpcError::from(tl::types::RpcError {
            error_code: 420,
            error_message: message.into(),
        });
        assert_eq!((error.name.as_str(), error.value), (name, value));
    }
}
