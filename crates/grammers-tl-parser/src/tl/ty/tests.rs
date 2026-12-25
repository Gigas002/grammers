use super::*;

#[test]
fn check_empty_simple() {
    assert_eq!(Type::from_str(""), Err(ParamParseError::Empty));
}

#[test]
fn check_simple() {
    assert_eq!(
        Type::from_str("foo"),
        Ok(Type {
            full_name: "foo".into(),
            name_start_idx: 0,
            bare: true,
            generic_ref: false,
            generic_arg: None,
        })
    );
}

#[test]
fn check_empty_namespaced() {
    assert_eq!(Type::from_str("."), Err(ParamParseError::Empty));
    assert_eq!(Type::from_str(".."), Err(ParamParseError::Empty));
    assert_eq!(Type::from_str(".foo"), Err(ParamParseError::Empty));
    assert_eq!(Type::from_str("foo."), Err(ParamParseError::Empty));
    assert_eq!(Type::from_str("foo..foo"), Err(ParamParseError::Empty));
    assert_eq!(Type::from_str(".foo."), Err(ParamParseError::Empty));
}

#[test]
fn check_namespaced() {
    assert_eq!(
        Type::from_str("foo.bar.baz"),
        Ok(Type {
            full_name: "foo.bar.baz".into(),
            name_start_idx: 8,
            bare: true,
            generic_ref: false,
            generic_arg: None,
        })
    );
}

#[test]
fn check_bare() {
    assert!(matches!(Type::from_str("foo"), Ok(Type { bare: true, .. })));
    assert!(matches!(
        Type::from_str("Foo"),
        Ok(Type { bare: false, .. })
    ));
    assert!(matches!(
        Type::from_str("Foo.bar"),
        Ok(Type { bare: true, .. })
    ));
    assert!(matches!(
        Type::from_str("Foo.Bar"),
        Ok(Type { bare: false, .. })
    ));
    assert!(matches!(
        Type::from_str("foo.Bar"),
        Ok(Type { bare: false, .. })
    ));
    assert!(matches!(
        Type::from_str("!bar"),
        Ok(Type { bare: true, .. })
    ));
    assert!(matches!(
        Type::from_str("!foo.Bar"),
        Ok(Type { bare: false, .. })
    ));
}

#[test]
fn check_generic_ref() {
    assert!(matches!(
        Type::from_str("f"),
        Ok(Type {
            generic_ref: false,
            ..
        })
    ));
    assert!(matches!(
        Type::from_str("!f"),
        Ok(Type {
            generic_ref: true,
            ..
        })
    ));
    assert!(matches!(
        Type::from_str("!Foo"),
        Ok(Type {
            generic_ref: true,
            ..
        })
    ));
    assert!(matches!(
        Type::from_str("!X"),
        Ok(Type {
            generic_ref: true,
            ..
        })
    ));
}

#[test]
fn check_generic_arg() {
    assert!(matches!(
        Type::from_str("foo.bar"),
        Ok(Type {
            generic_arg: None,
            ..
        })
    ));
    assert!(matches!(
        Type::from_str("foo<bar>"),
        Ok(Type {
            generic_arg: Some(x),
            ..
        }) if *x == "bar".parse().unwrap(),
    ));
    assert!(matches!(
        Type::from_str("foo<bar.Baz>"),
        Ok(Type {
            generic_arg: Some(x),
            ..
        }) if *x == "bar.Baz".parse().unwrap(),
    ));
    assert!(matches!(
        Type::from_str("foo<!bar.baz>"),
        Ok(Type {
            generic_arg: Some(x),
            ..
        }) if *x == "!bar.baz".parse().unwrap(),
    ));
    assert!(matches!(
        Type::from_str("foo<bar<baz>>"),
        Ok(Type {
            generic_arg: Some(x),
            ..
        }) if *x == "bar<baz>".parse().unwrap(),
    ));
}
