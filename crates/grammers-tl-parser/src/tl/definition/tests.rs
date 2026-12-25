use super::*;
use crate::tl::Flag;

#[test]
fn parse_empty_def() {
    assert_eq!(Definition::from_str(""), Err(ParseError::Empty));
}

#[test]
fn parse_bad_id() {
    let bad = u32::from_str_radix("bar", 16).unwrap_err();
    let bad_q = u32::from_str_radix("?", 16).unwrap_err();
    let bad_empty = u32::from_str_radix("", 16).unwrap_err();
    assert_eq!(
        Definition::from_str("foo#bar = baz"),
        Err(ParseError::InvalidId(bad))
    );
    assert_eq!(
        Definition::from_str("foo#? = baz"),
        Err(ParseError::InvalidId(bad_q))
    );
    assert_eq!(
        Definition::from_str("foo# = baz"),
        Err(ParseError::InvalidId(bad_empty))
    );
}

#[test]
fn parse_no_name() {
    assert_eq!(Definition::from_str(" = foo"), Err(ParseError::MissingName));
}

#[test]
fn parse_no_type() {
    assert_eq!(Definition::from_str("foo"), Err(ParseError::MissingType));
    assert_eq!(Definition::from_str("foo = "), Err(ParseError::MissingType));
}

#[test]
fn parse_unimplemented() {
    assert_eq!(
        Definition::from_str("int ? = Int"),
        Err(ParseError::NotImplemented)
    );
}

#[test]
fn parse_override_id() {
    let def = "rpc_answer_dropped msg_id:long seq_no:int bytes:int = RpcDropAnswer";
    assert_eq!(Definition::from_str(def).unwrap().id, 0xa43ad8b7);

    let def = "rpc_answer_dropped#123456 msg_id:long seq_no:int bytes:int = RpcDropAnswer";
    assert_eq!(Definition::from_str(def).unwrap().id, 0x123456);
}

#[test]
fn parse_valid_definition() {
    let def = Definition::from_str("a#1=d").unwrap();
    assert_eq!(def.full_name, "a");
    assert_eq!(def.id, 1);
    assert_eq!(def.params.len(), 0);
    assert_eq!(
        def.ty,
        Type {
            full_name: "d".into(),
            name_start_idx: 0,
            bare: true,
            generic_ref: false,
            generic_arg: None,
        }
    );

    let def = Definition::from_str("a=d<e>").unwrap();
    assert_eq!(def.full_name, "a");
    assert_ne!(def.id, 0);
    assert_eq!(def.params.len(), 0);
    assert_eq!(
        def.ty,
        Type {
            full_name: "d".into(),
            name_start_idx: 0,
            bare: true,
            generic_ref: false,
            generic_arg: Some(Box::new("e".parse().unwrap())),
        }
    );

    let def = Definition::from_str("a b:c = d").unwrap();
    assert_eq!(def.full_name, "a");
    assert_ne!(def.id, 0);
    assert_eq!(def.params.len(), 1);
    assert_eq!(
        def.ty,
        Type {
            full_name: "d".into(),
            name_start_idx: 0,
            bare: true,
            generic_ref: false,
            generic_arg: None,
        }
    );

    let def = Definition::from_str("a#1 {b:Type} c:!b = d").unwrap();
    assert_eq!(def.full_name, "a");
    assert_eq!(def.id, 1);
    assert_eq!(def.params.len(), 1);
    assert!(matches!(
        def.params[0].ty,
        ParameterType::Normal (NormalParameterType{
            ty: Type { generic_ref, .. },
            ..
        }) if generic_ref
    ));
    assert_eq!(
        def.ty,
        Type {
            full_name: "d".into(),
            name_start_idx: 0,
            bare: true,
            generic_ref: false,
            generic_arg: None,
        }
    );
}

#[test]
fn parse_multiline_definition() {
    let def = "
        first#1 lol:param
          = t;
        ";

    assert_eq!(Definition::from_str(def).unwrap().id, 1);

    let def = "
        second#2
          lol:String
        = t;
        ";

    assert_eq!(Definition::from_str(def).unwrap().id, 2);

    let def = "
        third#3

          lol:String

        =
                 t;
        ";

    assert_eq!(Definition::from_str(def).unwrap().id, 3);
}

#[test]
fn parse_complete() {
    let def = "ns1.name#123 {X:Type} flags:# pname:flags.10?ns2.Vector<!X> = ns3.Type";
    assert_eq!(
        Definition::from_str(def),
        Ok(Definition {
            full_name: "ns1.name".into(),
            name_start_idx: 4,
            id: 0x123,
            params: vec![
                Parameter {
                    name: "flags".into(),
                    ty: ParameterType::Flags,
                },
                Parameter {
                    name: "pname".into(),
                    ty: ParameterType::Normal(NormalParameterType {
                        ty: Type {
                            full_name: "ns2.Vector".into(),
                            name_start_idx: 4,
                            bare: false,
                            generic_ref: false,
                            generic_arg: Some(Box::new(Type {
                                full_name: "X".into(),
                                name_start_idx: 0,
                                bare: false,
                                generic_ref: true,
                                generic_arg: None,
                            })),
                        },
                        flag: Some(Flag {
                            name: "flags".into(),
                            index: 10
                        })
                    }),
                },
            ],
            ty: Type {
                full_name: "ns3.Type".into(),
                name_start_idx: 4,
                bare: false,
                generic_ref: false,
                generic_arg: None,
            },
            category: Category::Types,
        })
    );
}

#[test]
fn parse_missing_generic() {
    let def = "name param:!X = Type";
    assert_eq!(
        Definition::from_str(def),
        Err(ParseError::InvalidParam(ParamParseError::MissingDef))
    );

    let def = "name {X:Type} param:!Y = Type";
    assert_eq!(
        Definition::from_str(def),
        Err(ParseError::InvalidParam(ParamParseError::MissingDef))
    );
}

#[test]
fn parse_unknown_flags() {
    let def = "name param:flags.0?true = Type";
    assert_eq!(
        Definition::from_str(def),
        Err(ParseError::InvalidParam(ParamParseError::MissingDef))
    );

    let def = "name foo:# param:flags.0?true = Type";
    assert_eq!(
        Definition::from_str(def),
        Err(ParseError::InvalidParam(ParamParseError::MissingDef))
    );
}

#[test]
fn test_to_string() {
    let def = "ns1.name#123 {X:Type} flags:# pname:flags.10?ns2.Vector<!X> = ns3.Type";
    assert_eq!(Definition::from_str(def).unwrap().to_string(), def);
}
