use super::*;

#[test]
fn remove_comments_noop() {
    let data = "hello\nworld";
    assert_eq!(remove_tl_comments(data), data);

    let data = " \nhello\nworld\n ";
    assert_eq!(remove_tl_comments(data), data);
}

#[test]
fn remove_comments_leading() {
    let input = " // hello\n world ";
    let expected = " \n world ";
    assert_eq!(remove_tl_comments(input), expected);
}

#[test]
fn remove_comments_trailing() {
    let input = " \nhello \n // world \n \n ";
    let expected = " \nhello \n \n \n ";
    assert_eq!(remove_tl_comments(input), expected);
}

#[test]
fn remove_comments_many() {
    let input = "no\n//yes\nno\n//yes\nno\n";
    let expected = "no\n\nno\n\nno\n";
    assert_eq!(remove_tl_comments(input), expected);
}

#[test]
fn check_infer_id() {
    // Note the type `bytes`
    let def = "rpc_answer_dropped msg_id:long seq_no:int bytes:int = RpcDropAnswer";
    assert_eq!(infer_id(def), 0xa43ad8b7);

    // Note the use of angle brackets
    let def = "msgs_ack msg_ids:Vector<long> = MsgsAck";
    assert_eq!(infer_id(def), 0x62d6b459);

    // Note the use of curly brackets
    let def = "invokeAfterMsg {X:Type} msg_id:long query:!X = X";
    assert_eq!(infer_id(def), 0xcb9f372d);

    // Note the use of `true` flags
    let def = "inputMessagesFilterPhoneCalls flags:# missed:flags.0?true = MessagesFilter";
    assert_eq!(infer_id(def), 0x80c99768);
}

#[test]
fn check_remove_comments_with_other_languages() {
    let input = "// ключ 🔑\nfirst#1 = t; // é\n// second#2 = t;\nthird#3 = t;";
    let expected = "\nfirst#1 = t; \n\nthird#3 = t;";
    assert_eq!(remove_tl_comments(input), expected);
}
