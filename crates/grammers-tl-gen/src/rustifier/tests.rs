use super::*;

// Core methods

#[test]
fn check_rusty_type_name() {
    assert_eq!(rusty_type_name("ns.some_OK_name"), "SomeOkName");
}

// Definition methods

#[test]
fn check_def_type_name() {
    let def = "userEmpty = User".parse().unwrap();
    let name = definitions::type_name(&def);
    assert_eq!(name, "UserEmpty");
}

#[test]
fn check_def_qual_name() {
    let def = "userEmpty = User".parse().unwrap();
    let name = definitions::qual_name(&def);
    assert_eq!(name, "crate::types::UserEmpty");
}

#[test]
fn check_def_namespaced_qual_name() {
    let def = "upload.fileCdnRedirect = upload.File".parse().unwrap();
    let name = definitions::qual_name(&def);
    assert_eq!(name, "crate::types::upload::FileCdnRedirect");
}

#[test]
fn check_def_variant_name() {
    let def = "new_session_created = NewSession".parse().unwrap();
    let name = definitions::variant_name(&def);
    assert_eq!(name, "Created");
}

#[test]
fn check_def_empty_variant_name() {
    let def = "true = True".parse().unwrap();
    let name = definitions::variant_name(&def);
    assert_eq!(name, "True");
}

#[test]
fn check_def_self_variant_name() {
    let def = "inputPeerSelf = InputPeer".parse().unwrap();
    let name = definitions::variant_name(&def);
    assert_eq!(name, "PeerSelf");
}

#[test]
fn check_def_numeric_variant_name() {
    let def = "inputBotInlineMessageID64 = inputBotInlineMessageID"
        .parse()
        .unwrap();
    let name = definitions::variant_name(&def);
    assert_eq!(name, "Id64");
}

// Type methods

#[test]
fn check_type_type_name() {
    let ty = "storage.FileType".parse().unwrap();
    let name = types::type_name(&ty);
    assert_eq!(name, "FileType");
}

#[test]
fn check_type_qual_name() {
    let ty = "InputPeer".parse().unwrap();
    let name = types::qual_name(&ty);
    assert_eq!(name, "crate::enums::InputPeer");
}

#[test]
fn check_type_qual_namespaced_name() {
    let ty = "storage.FileType".parse().unwrap();
    let name = types::qual_name(&ty);
    assert_eq!(name, "crate::enums::storage::FileType");
}

#[test]
fn check_type_qual_bare_name() {
    let ty = "ipPort".parse().unwrap();
    let name = types::qual_name(&ty);
    assert_eq!(name, "crate::types::IpPort");
}

#[test]
fn check_type_qual_namespaced_bare_name() {
    let ty = "storage.fileUnknown".parse().unwrap();
    let name = types::qual_name(&ty);
    assert_eq!(name, "crate::types::storage::FileUnknown");
}

#[test]
fn check_type_bytes_qual_name() {
    let ty = "bytes".parse().unwrap();
    let name = types::qual_name(&ty);
    assert_eq!(name, "Vec<u8>");
}

#[test]
fn check_type_large_int_qual_name() {
    let ty = "int256".parse().unwrap();
    let name = types::qual_name(&ty);
    assert_eq!(name, "[u8; 32]");
}

#[test]
fn check_type_raw_vec_qual_name() {
    let ty = "vector<long>".parse().unwrap();
    let name = types::qual_name(&ty);
    assert_eq!(name, "crate::RawVec<i64>");
}

#[test]
fn check_type_vec_qual_name() {
    let ty = "Vector<Bool>".parse().unwrap();
    let name = types::qual_name(&ty);
    assert_eq!(name, "Vec<bool>");
}

#[test]
fn check_type_generic_ref_qual_name() {
    let mut ty: Type = "X".parse().unwrap();
    ty.generic_ref = true;
    let name = types::qual_name(&ty);
    assert_eq!(name, "X");
}

#[test]
fn check_type_item_path() {
    let ty = "Vector<FileHash>".parse().unwrap();
    let name = types::item_path(&ty);
    assert_eq!(name, "Vec::<crate::enums::FileHash>");
}

#[test]
fn check_type_bytes_item_path() {
    let ty = "bytes".parse().unwrap();
    let name = types::item_path(&ty);
    assert_eq!(name, "Vec::<u8>");
}

#[test]
fn check_type_large_int_item_path() {
    let ty = "int256".parse().unwrap();
    let name = types::item_path(&ty);
    assert_eq!(name, "<[u8; 32]>");
}

// Parameter methods

#[test]
fn check_param_qual_name() {
    let param = "pts:int".parse().unwrap();
    let name = parameters::qual_name(&param);
    assert_eq!(name, "i32");
}

#[test]
fn check_param_flag_def_qual_name() {
    let param = "flags:#".parse().unwrap();
    let name = parameters::qual_name(&param);
    assert_eq!(name, "u32");
}

#[test]
fn check_param_flags_qual_name() {
    let param = "timeout:flags.1?int".parse().unwrap();
    let name = parameters::qual_name(&param);
    assert_eq!(name, "Option<i32>");
}

#[test]
fn check_param_true_flags_qual_name() {
    let param = "big:flags.0?true".parse().unwrap();
    let name = parameters::qual_name(&param);
    assert_eq!(name, "bool");
}

#[test]
fn check_param_attr_name() {
    let param = "access_hash:long".parse().unwrap();
    let name = parameters::attr_name(&param);
    assert_eq!(name, "access_hash");
}

#[test]
fn check_param_reserved_attr_name() {
    let param = "final:flags.0?true".parse().unwrap();
    let name = parameters::attr_name(&param);
    assert_eq!(name, "r#final");
}

#[test]
fn check_param_self_attr_name() {
    let param = "self:flags.0?true".parse().unwrap();
    let name = parameters::attr_name(&param);
    assert_eq!(name, "is_self");
}
