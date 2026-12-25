use super::*;
use crate::tl::parameter_type::NormalParameterType;
use crate::tl::{Flag, Type};

#[test]
fn parse_empty_param() {
    for param_str in [":noname", "notype:", ":"] {
        assert_eq!(
            Parameter::from_str(param_str),
            Err(ParamParseError::Empty),
            "Parameter::from_str({param_str:?})"
        );
    }
}

#[test]
fn parse_unknown_param() {
    for param_str in ["", "no colon", "colonless"] {
        assert_eq!(
            Parameter::from_str(param_str),
            Err(ParamParseError::NotImplemented),
            "Parameter::from_str({param_str:?})"
        );
    }
}

#[test]
fn parse_bad_flags() {
    for param_str in ["foo:bar?", "foo:?bar?", "foo:bar?baz", "foo:bar.baz?qux"] {
        assert_eq!(
            Parameter::from_str(param_str),
            Err(ParamParseError::InvalidFlag),
            "Parameter::from_str({param_str:?})"
        );
    }
}

#[test]
fn parse_bad_generics() {
    assert_eq!(
        Parameter::from_str("foo:<bar"),
        Err(ParamParseError::InvalidGeneric)
    );
    assert_eq!(
        Parameter::from_str("foo:bar<"),
        Err(ParamParseError::InvalidGeneric)
    );
}

#[test]
fn parse_type_def_param() {
    assert_eq!(
        Parameter::from_str("{a:Type}"),
        Err(ParamParseError::TypeDef { name: "a".into() })
    );
}

#[test]
fn parse_unknown_def_param() {
    assert_eq!(
        Parameter::from_str("{a:foo}"),
        Err(ParamParseError::MissingDef)
    );
}

#[test]
fn parse_valid_param() {
    assert_eq!(
        Parameter::from_str("foo:#"),
        Ok(Parameter {
            name: "foo".into(),
            ty: ParameterType::Flags
        })
    );
    assert_eq!(
        Parameter::from_str("foo:!bar"),
        Ok(Parameter {
            name: "foo".into(),
            ty: ParameterType::Normal(NormalParameterType {
                ty: Type {
                    full_name: "bar".into(),
                    name_start_idx: 0,
                    bare: true,
                    generic_ref: true,
                    generic_arg: None,
                },
                flag: None,
            })
        })
    );
    assert_eq!(
        Parameter::from_str("foo:bar.1?baz"),
        Ok(Parameter {
            name: "foo".into(),
            ty: ParameterType::Normal(NormalParameterType {
                ty: Type {
                    full_name: "baz".into(),
                    name_start_idx: 0,
                    bare: true,
                    generic_ref: false,
                    generic_arg: None,
                },
                flag: Some(Flag {
                    name: "bar".into(),
                    index: 1,
                }),
            })
        })
    );
    assert_eq!(
        Parameter::from_str("foo:bar<baz>"),
        Ok(Parameter {
            name: "foo".into(),
            ty: ParameterType::Normal(NormalParameterType {
                ty: Type {
                    full_name: "bar".into(),
                    name_start_idx: 0,
                    bare: true,
                    generic_ref: false,
                    generic_arg: Some(Box::new("baz".parse().unwrap())),
                },
                flag: None,
            })
        })
    );
    assert_eq!(
        Parameter::from_str("foo:bar.1?baz<qux>"),
        Ok(Parameter {
            name: "foo".into(),
            ty: ParameterType::Normal(NormalParameterType {
                ty: Type {
                    full_name: "baz".into(),
                    name_start_idx: 0,
                    bare: true,
                    generic_ref: false,
                    generic_arg: Some(Box::new("qux".parse().unwrap())),
                },
                flag: Some(Flag {
                    name: "bar".into(),
                    index: 1,
                }),
            })
        })
    );
}
