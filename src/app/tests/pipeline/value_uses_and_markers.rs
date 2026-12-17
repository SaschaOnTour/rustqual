//! End to end: which uses of a function spend its `qual:api`, and which only may
//! be one and must not accuse the marker.

use super::analysed_as;

#[test]
fn a_marker_on_a_function_used_as_a_value_does_not_ask_to_delete_it() {
    // `work` cannot be named from outside, so the marker never applied. But
    // production uses it: "use it or delete it" would be the wrong advice.
    let analysis = analysed_as(
        "src/lib.rs",
        "mod inner {\n// qual:api\npub fn work() -> u8 { 1 }\n}\n\
         pub static TABLE: [fn() -> u8; 1] = [inner::work];",
    );
    let reasons: Vec<&str> = analysis
        .findings
        .orphan_suppressions
        .iter()
        .filter_map(|o| o.reason.as_deref())
        .collect();
    assert_eq!(reasons.len(), 1, "{reasons:?}");
    assert!(!reasons[0].contains("delete it"), "{reasons:?}");
}

/// `config` is spelled or bound here, never used: the marker on `fn config`
/// keeps its job.
const NOT_A_USE: &[(&str, &str)] = &[
    ("a local", "{ let config = 2; let x = config; x }"),
    (
        "a format argument's name",
        "{ println!(\"{config}\", config = 3); 1 }",
    ),
    (
        "a local inside a block macro",
        "run! { let config = 3; let x = config + 1; x }",
    ),
    ("quoted", "{ let s = stringify!(config + 1); 1 }"),
    (
        "a matches! pattern",
        "{ let b = matches!(o(), (config, _)); 1 }",
    ),
    ("a local as an argument", "{ let config = 2; id(config) }"),
    (
        "a local in a struct literal",
        "{ let config = 2; X { config }.config }",
    ),
    ("a cfg option", "{ let b = cfg!(config); 1 }"),
    (
        "another type's function in a serde attribute",
        "{ struct S { #[serde(skip_serializing_if = \"Vec::config\")] p: u8 } 1 }",
    ),
    (
        "a call quoted in foreign syntax",
        "{ ext::map! { \"a\" => quote!(wrap(config)) }; 1 }",
    ),
    (
        "a constant of the standard library",
        "{ assert!(!std::env::consts::config.is_empty()); 1 }",
    ),
    ("a quoted call", "{ let t = quote! { config() }; 1 }"),
    (
        "a call quoted for syn",
        "{ let t = parse_quote! { config() }; 1 }",
    ),
    (
        "a quotation inside a list",
        "{ let t = vec![quote! { config() }]; 1 }",
    ),
    (
        "a quoted call that does not read as Rust",
        "{ let t = quote! { #a config() }; 1 }",
    ),
    (
        "a quoted call in foreign syntax",
        "{ ext::map! { \"a\" => stringify!(config()) }; 1 }",
    ),
    (
        "a called local in foreign syntax",
        "{ ext::map! { \"a\" => { let config = || 2; config() } }; 1 }",
    ),
    (
        "a local an own macro calls",
        "{ macro_rules! run { ($f:ident) => { $f() } } let config = || 2; run!(config); 1 }",
    ),
    (
        "a quoted invocation of an own macro that calls",
        "{ macro_rules! run { ($f:ident) => { $f() } } stringify!(run!(config)); 1 }",
    ),
    (
        "a field only a test build has",
        "{ let s = S { #[cfg(test)] f: config }; 1 }",
    ),
    (
        "a call in a macro in an attribute",
        "{ struct S { #[arg(default_values_t = vec![config()])] p: u8 } 1 }",
    ),
    (
        "a name at the end of one entry, a group at the start of the next",
        "{ ext::routes! { GET config, (a) b }; 1 }",
    ),
    // Parsed as Rust, so the walk knows what the tokens alone do not say.
    (
        "a closure parameter in a macro",
        "{ assert!(xs().iter().any(|config| config(3))); 1 }",
    ),
    (
        "a called local of a block macro",
        "{ spawn!({ let config = o(); config(2) }); 1 }",
    ),
    (
        "a declaration in a macro",
        "{ fns! { pub fn config(d: u64) -> u64 { d >> 8 } } 1 }",
    ),
    (
        "a declaration in syntax that is not Rust",
        "{ ffi! { fn config(x: u8) -> u8 = \"c_config\"; } 1 }",
    ),
    ("a nested cfg option", "{ let b = cfg!(any(config)); 1 }"),
    // Possibly a use, and no more than that: it must not accuse the marker.
    ("a foreign macro's argument", "{ ext::log!(config); 1 }"),
    (
        "a foreign macro in foreign syntax",
        "{ ext::map! { \"a\" => vec![wrap(config)] }; 1 }",
    ),
    (
        "a foreign macro in a foreign macro's syntax",
        "{ ext::map! { \"a\" => ext::list![wrap(config)] }; 1 }",
    ),
    (
        "a foreign macro around one of the standard library",
        "{ ext::log!(vec![config]); 1 }",
    ),
    (
        "a foreign macro named like one of the standard library",
        "{ let a = ext::vec![config]; 1 }",
    ),
    (
        "a foreign macro in an attribute",
        "{ struct S { #[arg(default_values_t = ext::list![config()])] p: u8 } 1 }",
    ),
    (
        "a quoted foreign macro",
        "{ stringify!(ext::list![config()]); 1 }",
    ),
    (
        "a local a macro binds",
        "{ pin! { let config = 3; } let x = &config; 1 }",
    ),
    (
        "a local a macro binds by name",
        "{ bind!(config); id(config) }",
    ),
    (
        "a local an own macro binds that is named like one of the standard library",
        "{ macro_rules! vec { ($n:ident) => { let $n = || 2; } } vec!(config); config() }",
    ),
    (
        "a local that may not exist",
        "{ #[cfg(unix)] let config = 3; id(config) }",
    ),
    (
        "a called local in a macro",
        "{ let config = || 2; println!(\"{}\", config()); 1 }",
    ),
    (
        "an assert_matches! pattern",
        "{ assert_matches!(o(), Some(config)); 1 }",
    ),
    (
        "a foreign macro's table",
        "{ ext::map! { \"a\" => wrap(config) }; 1 }",
    ),
];

#[test]
fn a_name_that_is_no_use_does_not_spend_a_marker() {
    let spent: Vec<&str> = NOT_A_USE
        .iter()
        .filter(|(_, body)| {
            let code = format!(
                "// qual:api\npub fn config() -> u8 {{ 1 }}\npub fn run() -> u8 {{ {body} }}"
            );
            let analysis = analysed_as("src/lib.rs", &code);
            !analysis.findings.orphan_suppressions.is_empty()
        })
        .map(|(label, _)| *label)
        .collect();
    assert!(spent.is_empty(), "reported as spent: {spent:?}");
}

#[test]
fn a_marker_spent_by_a_value_use_says_uses_not_calls() {
    let analysis = analysed_as(
        "src/lib.rs",
        "// qual:api\npub fn work() -> u8 { 1 }\npub static TABLE: [fn() -> u8; 1] = [work];",
    );
    let orphans = &analysis.findings.orphan_suppressions;
    assert_eq!(orphans.len(), 1, "{orphans:?}");
    let reason = orphans[0].reason.as_deref().unwrap_or_default();
    assert!(reason.starts_with("production uses work"), "{reason}");
}

/// `work` is used, but not in a way the marker check may rely on.
const PERHAPS_USED: &[(&str, &str)] = &[
    (
        "an alias",
        "use inner::work as task;\npub fn run() { let f: fn() = task; f(); }",
    ),
    (
        "a called alias",
        "use inner::work as task;\npub fn run() { task(); }",
    ),
    ("a foreign macro", "ext::table!(inner::work);"),
];

#[test]
fn a_marker_on_a_function_perhaps_used_does_not_ask_to_delete_it() {
    for (label, user) in PERHAPS_USED {
        let code = format!("mod inner {{\n// qual:api\npub fn work() {{}}\n}}\n{user}");
        let analysis = analysed_as("src/lib.rs", &code);
        let reasons: Vec<&str> = analysis
            .findings
            .orphan_suppressions
            .iter()
            .filter_map(|o| o.reason.as_deref())
            .collect();
        assert_eq!(reasons.len(), 1, "{label}: {reasons:?}");
        assert!(!reasons[0].contains("delete it"), "{label}: {reasons:?}");
    }
}

#[test]
fn a_use_after_a_macro_spends_the_marker() {
    // The macro's surroundings end with it, and what it merely reads stays
    // what it was.
    let code = "// qual:api\npub fn config() -> u8 { 1 }\n\
                pub fn run() { println!(\"{}\", 1); let f = config; f(); }";
    let analysis = analysed_as("src/lib.rs", code);
    assert_eq!(analysis.findings.orphan_suppressions.len(), 1);
}
