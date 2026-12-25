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
