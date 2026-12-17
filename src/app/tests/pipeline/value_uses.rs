//! End to end: what a function used only as a value means for dead code,
//! TQ-003 and the stale-marker check, which read the same names differently.

use super::analysed_as;
use crate::app::pipeline::run_analysis;
use crate::config::Config;
use crate::domain::findings::{DryFindingKind, TqFindingKind};
use crate::report::AnalysisResult;

/// The DRY-002 and TQ-003 findings, as `(dead, untested)` line numbers.
fn dead_and_untested(analysis: &AnalysisResult) -> (Vec<usize>, Vec<usize>) {
    let dead = analysis
        .findings
        .dry
        .iter()
        .filter(|f| {
            matches!(
                f.kind,
                DryFindingKind::DeadCodeUncalled | DryFindingKind::DeadCodeTestOnly
            )
        })
        .map(|f| f.common.line)
        .collect();
    let untested = analysis
        .findings
        .test_quality
        .iter()
        .filter(|f| f.kind == TqFindingKind::Untested)
        .map(|f| f.common.line)
        .collect();
    (dead, untested)
}

#[test]
fn a_function_tests_run_through_a_table_is_neither_dead_nor_untested() {
    // `run` is tested and calls `work` through `TABLE`. The call graph has no
    // edge through a static, so counting the table as a production call would
    // report `work` as untested.
    let analysis = analysed_as(
        "src/main.rs",
        "fn work() -> u8 { 1 }\nstatic TABLE: [fn() -> u8; 1] = [work];\n\
         fn run() -> u8 { TABLE[0]() }\nfn main() { run(); }\n\
         #[cfg(test)]\nmod t { #[test] fn t() { assert_eq!(super::run(), 1); } }",
    );
    assert_eq!(dead_and_untested(&analysis), (vec![], vec![]));
}

#[test]
fn a_function_serde_calls_is_neither_dead_nor_untested() {
    // No call edge leads from a test through derived code either.
    let analysis = analysed_as(
        "src/main.rs",
        "fn port() -> u16 { 1 }\nstruct C { #[serde(default = \"port\")] p: u16 }\nfn main() {}",
    );
    assert_eq!(dead_and_untested(&analysis), (vec![], vec![]));
}

#[test]
fn a_local_sharing_a_dead_functions_name_leaves_it_dead() {
    // The reason every bare path could not simply count: `config` the local
    // must neither revive `fn config` nor turn the finding into "untested".
    let analysis = analysed_as(
        "src/main.rs",
        "fn config() -> u8 { 1 }\nfn main() { let config = 2; let x = config; drop(x + 1); }",
    );
    assert_eq!(dead_and_untested(&analysis), (vec![1], vec![]));
}

#[test]
fn a_test_using_a_function_as_a_value_tests_it() {
    let analysis = analysed_as(
        "src/main.rs",
        "fn work() -> u8 { 1 }\nfn main() { work(); }\n\
         #[cfg(test)]\nmod t { #[test] fn t() { let f: fn() -> u8 = super::work; assert_eq!(f(), 1); } }",
    );
    assert_eq!(dead_and_untested(&analysis), (vec![], vec![]));
}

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
    ("a nested cfg option", "{ let b = cfg!(any(config)); 1 }"),
    // Possibly a use, and no more than that: it must not accuse the marker.
    ("a foreign macro's argument", "{ ext::log!(config); 1 }"),
    (
        "a foreign macro in foreign syntax",
        "{ ext::map! { \"a\" => vec![wrap(config)] }; 1 }",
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

/// A library file and an integration test that puts its functions in a table.
fn analysed_with_integration_test(lib: &str, table: &str) -> AnalysisResult {
    let test = format!(
        "static TABLE: &[fn() -> u8] = &[{table}];\n#[test]\nfn t() {{ assert_eq!(TABLE[0](), 1); }}"
    );
    let parsed = [("src/lib.rs", lib), ("tests/it.rs", test.as_str())]
        .map(|(path, code)| {
            let syntax = syn::parse_file(code).unwrap();
            (path.to_string(), code.to_string(), syntax)
        })
        .to_vec();
    run_analysis(parsed, &Config::default())
}

#[test]
fn a_table_in_an_integration_test_is_a_test_use() {
    let analysis = analysed_with_integration_test(
        "pub fn work() -> u8 { 1 }\n// qual:api\npub fn run() -> u8 { work() }",
        "krate::work, krate::run",
    );
    assert_eq!(dead_and_untested(&analysis), (vec![], vec![]));
    let marked =
        analysed_with_integration_test("// qual:api\npub fn work() -> u8 { 1 }", "krate::work");
    let orphans = &marked.findings.orphan_suppressions;
    assert!(orphans.is_empty(), "{orphans:?}");
}

#[test]
fn a_local_passed_on_leaves_a_dead_function_dead_not_untested() {
    let analysis = analysed_as(
        "src/main.rs",
        "fn config() -> u8 { 1 }\nfn main() { let config = String::new(); drop(config); }",
    );
    assert_eq!(dead_and_untested(&analysis), (vec![1], vec![]));
}

#[test]
fn parentheses_around_a_callback_change_nothing() {
    let judged = |argument: &str| {
        let code = format!("fn work() {{}}\nfn main() {{ each({argument}); }}");
        dead_and_untested(&analysed_as("src/main.rs", &code))
    };
    assert_eq!(judged("work"), (vec![], vec![1]));
    assert_eq!(judged("(work)"), judged("work"));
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

/// Production calls `work`; the test uses it only in a way that is uncertain.
const PERHAPS_TESTED: &[(&str, &str)] = &[
    ("a list", "for f in vec![super::work] { f(); }"),
    (
        "foreign syntax",
        "let t = phf_map! { \"a\" => super::work }; t(); ",
    ),
    (
        "an alias",
        "use super::work as w; for f in vec![w] { f(); }",
    ),
];

#[test]
fn a_function_a_test_perhaps_uses_is_not_untested() {
    for (label, body) in PERHAPS_TESTED {
        let code = format!(
            "fn work() {{}}\nfn main() {{ work(); }}\n\
             #[cfg(test)]\nmod t {{ #[test] fn t() {{ {body} }} }}"
        );
        let judged = dead_and_untested(&analysed_as("src/main.rs", &code));
        assert_eq!(judged, (vec![], vec![]), "{label}");
    }
}

#[test]
fn a_function_production_calls_needs_a_test() {
    // Called by name or handed on: both are calls for TQ-003, not values.
    // In a macro too, even where its tokens read as nothing.
    for user in [
        "work();",
        "xs().for_each(work);",
        "println!(\"{}\", work());",
        "routes! { GET \"/x\" work() }",
    ] {
        let code = format!("fn work() {{}}\nfn main() {{ {user} }}");
        let judged = dead_and_untested(&analysed_as("src/main.rs", &code));
        assert_eq!(judged, (vec![], vec![1]), "{user}");
    }
}
