use super::*;

#[test]
fn test_symbol_pattern_all_matchers_parse() {
    let toml_str = r#"
        [[pattern]]
        name = "everything"
        forbidden_in = ["src/**"]
        forbid_path_prefix = ["tokio::"]
        forbid_method_call = ["unwrap"]
        forbid_function_call = ["Box::new"]
        forbid_macro_call = ["println"]
        forbid_item_kind = ["unsafe_fn"]
        forbid_derive = ["Serialize"]
        forbid_glob_import = true
        regex = 'some\s+pattern'
        reason = "kitchen sink"
    "#;
    let c: ArchitectureConfig = toml::from_str(toml_str).unwrap();
    assert_eq!(c.patterns.len(), 1);
    let p = &c.patterns[0];
    assert_eq!(p.name, "everything");
    assert_eq!(
        p.forbidden_in.as_ref().unwrap(),
        &vec!["src/**".to_string()]
    );
    assert!(p.allowed_in.is_none());
    assert_eq!(
        p.forbid_path_prefix.as_ref().unwrap(),
        &vec!["tokio::".to_string()]
    );
    assert_eq!(
        p.forbid_method_call.as_ref().unwrap(),
        &vec!["unwrap".to_string()]
    );
    assert_eq!(
        p.forbid_function_call.as_ref().unwrap(),
        &vec!["Box::new".to_string()]
    );
    assert_eq!(
        p.forbid_macro_call.as_ref().unwrap(),
        &vec!["println".to_string()]
    );
    assert_eq!(
        p.forbid_item_kind.as_ref().unwrap(),
        &vec!["unsafe_fn".to_string()]
    );
    assert_eq!(
        p.forbid_derive.as_ref().unwrap(),
        &vec!["Serialize".to_string()]
    );
    assert_eq!(p.forbid_glob_import, Some(true));
    // Omitted → `default_true`: prelude globs are exempt unless opted out.
    assert!(
        p.allow_prelude_glob,
        "allow_prelude_glob must default to true"
    );
    assert_eq!(p.regex.as_deref(), Some(r"some\s+pattern"));
}

#[test]
fn forbid_glob_import_can_opt_out_of_prelude_exemption() {
    let toml_str = r#"
        [[pattern]]
        name = "no-globs-at-all"
        forbidden_in = ["src/**"]
        forbid_glob_import = true
        allow_prelude_glob = false
        reason = "strict: even prelude globs are banned"
    "#;
    let c: ArchitectureConfig = toml::from_str(toml_str).unwrap();
    let p = &c.patterns[0];
    assert_eq!(p.forbid_glob_import, Some(true));
    assert!(
        !p.allow_prelude_glob,
        "explicit allow_prelude_glob = false must be honoured"
    );
}

#[test]
fn test_symbol_pattern_allowed_in_alternative() {
    let toml_str = r#"
        [[pattern]]
        name = "anyhow_only_at_boundary"
        allowed_in = ["src/main.rs", "tests/**"]
        forbid_path_prefix = ["anyhow::"]
        reason = "typed errors outside main"
    "#;
    let c: ArchitectureConfig = toml::from_str(toml_str).unwrap();
    let p = &c.patterns[0];
    assert!(p.forbidden_in.is_none());
    assert_eq!(p.allowed_in.as_ref().unwrap().len(), 2);
}

#[test]
fn test_allow_prelude_glob_default_is_true() {
    // `#[serde(default = "default_true")]` is dispatched by dynamic string
    // lookup, invisible to the call-graph-based untested check. Direct call
    // pins the value (prelude globs exempt unless opted out).
    assert!(default_true());
}
