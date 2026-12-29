use super::*;

// ── Serde attribute tests ────────────────────────────────

#[test]
fn test_serde_deserialize_with_not_dead_code() {
    let code = r#"
        fn custom_de<'de, D: serde::Deserializer<'de>>(d: D) -> Result<i32, D::Error> {
            let v: i32 = serde::Deserialize::deserialize(d)?;
            Ok(v)
        }
        #[derive(serde::Deserialize)]
        struct Foo {
            #[serde(deserialize_with = "custom_de")]
            value: i32,
        }
    "#;
    let warnings = detect_unmarked(code);
    assert!(
        !warnings.iter().any(|w| w.function_name() == "custom_de"),
        "Function referenced by #[serde(deserialize_with)] should not be flagged"
    );
}

#[test]
fn test_serde_serialize_with_not_dead_code() {
    let code = r#"
        fn custom_ser<S: serde::Serializer>(v: &i32, s: S) -> Result<S::Ok, S::Error> {
            s.serialize_i32(*v)
        }
        #[derive(serde::Serialize)]
        struct Foo {
            #[serde(serialize_with = "custom_ser")]
            value: i32,
        }
    "#;
    let warnings = detect_unmarked(code);
    assert!(
        !warnings.iter().any(|w| w.function_name() == "custom_ser"),
        "Function referenced by #[serde(serialize_with)] should not be flagged"
    );
}

#[test]
fn test_serde_default_fn_not_dead_code() {
    let code = r#"
        fn default_val() -> i32 { 42 }
        #[derive(serde::Deserialize)]
        struct Foo {
            #[serde(default = "default_val")]
            value: i32,
        }
    "#;
    let warnings = detect_unmarked(code);
    assert!(
        !warnings.iter().any(|w| w.function_name() == "default_val"),
        "Function referenced by #[serde(default = \"fn\")] should not be flagged"
    );
}

#[test]
fn test_serde_qualified_path_not_dead_code() {
    let code = r#"
        mod helpers {
            pub fn custom_de<'de, D: serde::Deserializer<'de>>(d: D) -> Result<i32, D::Error> {
                let v: i32 = serde::Deserialize::deserialize(d)?;
                Ok(v)
            }
        }
        #[derive(serde::Deserialize)]
        struct Foo {
            #[serde(deserialize_with = "helpers::custom_de")]
            value: i32,
        }
    "#;
    let warnings = detect_unmarked(code);
    assert!(
        !warnings.iter().any(|w| w.function_name() == "custom_de"),
        "Qualified serde fn ref (helpers::custom_de) should not be flagged"
    );
}

#[test]
fn test_serde_with_module_not_dead_code() {
    let code = r#"
        mod my_format {
            pub fn serialize<S: serde::Serializer>(_v: &i32, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_i32(0)
            }
            pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<i32, D::Error> {
                let v: i32 = serde::Deserialize::deserialize(d)?;
                Ok(v)
            }
        }
        struct Foo {
            #[serde(with = "my_format")]
            value: i32,
        }
    "#;
    let warnings = detect_unmarked(code);
    // "serialize" and "deserialize" are universal methods, so they'd be excluded anyway
    // but let's make sure neither triggers
    assert!(
        !warnings.iter().any(|w| w.function_name() == "serialize"),
        "Function referenced via #[serde(with)] should not be flagged"
    );
}

#[test]
fn test_serde_default_without_value_ignored() {
    // #[serde(default)] without = "fn" should not crash or extract anything
    let code = r#"
        fn unused_fn() { let x = 1; }
        #[derive(serde::Deserialize)]
        struct Foo {
            #[serde(default)]
            value: i32,
        }
    "#;
    let warnings = detect_unmarked(code);
    assert!(
        warnings.iter().any(|w| w.function_name() == "unused_fn"),
        "Unrelated unused function should still be flagged"
    );
}

#[test]
fn test_serde_default_fn_cross_file_not_dead_code() {
    // File A defines default functions, File B uses them via #[serde(default = "...")]
    let code_a = r#"
        pub fn default_true() -> bool { true }
        pub fn default_adx_period() -> u32 { 14 }
    "#;
    let code_b = r#"
        #[derive(serde::Deserialize)]
        struct Config {
            #[serde(default = "default_true")]
            enabled: bool,
            #[serde(default = "default_adx_period")]
            adx_period: u32,
        }
    "#;
    let ast_a = syn::parse_file(code_a).expect("parse code_a");
    let ast_b = syn::parse_file(code_b).expect("parse code_b");
    let parsed = vec![
        (
            "src/config_defaults.rs".to_string(),
            code_a.to_string(),
            ast_a,
        ),
        ("src/config.rs".to_string(), code_b.to_string(), ast_b),
    ];
    let warnings = dead_code_in(
        &parsed,
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
        &std::collections::HashSet::new(),
    );
    assert!(
        !warnings.iter().any(|w| w.function_name() == "default_true"),
        "default_true referenced via #[serde(default)] in another file should not be flagged"
    );
    assert!(
        !warnings
            .iter()
            .any(|w| w.function_name() == "default_adx_period"),
        "default_adx_period referenced via #[serde(default)] in another file should not be flagged"
    );
}

#[test]
fn test_serde_default_fn_realistic_pattern() {
    let code = r#"
        fn default_true() -> bool { true }
        fn default_false() -> bool { false }
        fn default_period() -> u32 { 14 }
        fn default_threshold() -> f64 { 0.5 }

        #[derive(serde::Deserialize)]
        struct IndicatorConfig {
            #[serde(default = "default_true")]
            enabled: bool,
            #[serde(default = "default_false")]
            verbose: bool,
            #[serde(default = "default_period")]
            period: u32,
            #[serde(default = "default_threshold")]
            threshold: f64,
        }
    "#;
    let warnings = detect_unmarked(code);
    let flagged: Vec<&str> = warnings.iter().map(|w| w.function_name()).collect();
    assert!(
        !flagged.contains(&"default_true"),
        "default_true should not be flagged, got: {flagged:?}"
    );
    assert!(
        !flagged.contains(&"default_false"),
        "default_false should not be flagged, got: {flagged:?}"
    );
    assert!(
        !flagged.contains(&"default_period"),
        "default_period should not be flagged, got: {flagged:?}"
    );
    assert!(
        !flagged.contains(&"default_threshold"),
        "default_threshold should not be flagged, got: {flagged:?}"
    );
}
