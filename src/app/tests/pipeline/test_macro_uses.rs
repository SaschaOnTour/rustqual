//! What a test macro names is a use in test code: the strategies and the
//! configuration of `proptest!`, the helpers of `test_case`.

use crate::app::pipeline::run_analysis;
use crate::config::Config;
use crate::domain::findings::DryFindingKind;

/// The messages of the dead-code findings of `code` in `src/lib.rs`.
fn dead(code: &str) -> Vec<String> {
    let syntax = syn::parse_file(code).unwrap();
    let parsed = vec![("src/lib.rs".to_string(), code.to_string(), syntax)];
    dead_in(&run_analysis(parsed, &Config::default()))
}

/// The messages of the dead-code findings of `result`, sorted.
pub(super) fn dead_in(result: &crate::report::AnalysisResult) -> Vec<String> {
    let is_dead = |kind: &DryFindingKind| {
        matches!(
            kind,
            DryFindingKind::DeadCodeUncalled
                | DryFindingKind::DeadCodeTestOnly
                | DryFindingKind::DeadTypeUnused
                | DryFindingKind::DeadTypeTestOnly
                | DryFindingKind::FieldUnread
                | DryFindingKind::FieldTestOnly
        )
    };
    let found = result.findings.dry.iter().filter(|f| is_dead(&f.kind));
    let mut found: Vec<String> = found.map(|f| f.common.message.clone()).collect();
    found.sort();
    found
}

fn names_only(found: &[String], names: &[&str]) -> bool {
    let named = |name: &&str| found.iter().any(|m| m.contains(&format!("{name} —")));
    found.len() == names.len() && names.iter().all(named)
}

#[test]
fn what_a_proptest_draws_from_and_is_configured_by_is_used() {
    let code = r#"
        // qual:api
        pub fn run() {}
        #[cfg(test)]
        mod tests {
            use proptest::prelude::*;
            const CASES: u32 = 100;
            const OTHER_CASES: u32 = 10;
            const UNUSED_CASES: u32 = 100;
            #[derive(Debug, Clone)]
            struct Seed(u8);
            #[derive(Debug)]
            struct Drawn(u8);
            fn config() -> ProptestConfig { ProptestConfig::with_cases(CASES) }
            fn small() -> impl Strategy<Value = u8> { 0..10u8 }
            fn unused_strategy() -> impl Strategy<Value = u8> { 0..10u8 }
            proptest! {
                #![proptest_config(config())]
                #[test]
                fn holds(x in small()) { prop_assert!(x < 10); }
            }
            proptest! {
                #![proptest_config(ProptestConfig::with_cases(OTHER_CASES))]
                #[test]
                fn again(x in 0..3u8) { prop_assert!(x < 3); }
            }
            proptest! {
                #[test]
                fn typed(seed: Seed, drawn in any::<Drawn>()) { prop_assert!(true); }
            }
        }
    "#;
    let found = dead(code);
    assert!(
        names_only(&found, &["unused_strategy", "UNUSED_CASES"]),
        "{found:?}"
    );
}

#[test]
fn a_helper_a_test_case_hands_its_result_to_is_used() {
    let code = r#"
        // qual:api
        pub fn run() {}
        #[cfg(test)]
        mod tests {
            fn checks(x: u8) { assert!(x > 0); }
            fn unused_check(x: u8) { assert!(x > 0); }
            #[test_case::test_case(1 => using checks)]
            fn one(x: u8) -> u8 { x }
        }
    "#;
    let found = dead(code);
    assert!(names_only(&found, &["unused_check"]), "{found:?}");
}

#[test]
fn a_function_a_strategy_hands_on_and_a_field_it_reads_are_used() {
    for (strategy, expected) in [
        ("(0..5u8).prop_map(small)", vec!["unused", "v"]),
        (
            "(0..5u8).prop_filter(\"reason\", |x| small(*x) < 5)",
            vec!["unused", "v"],
        ),
        ("Just(Small { v: 1 }.v)", vec!["unused", "small"]),
        ("Just(small(Small { v: 1 }.v))", vec!["unused"]),
    ] {
        let code = format!(
            "// qual:api
            pub fn run() {{}}
            #[cfg(test)]
            mod tests {{
                use proptest::prelude::*;
                #[derive(Clone, Debug)] struct Small {{ v: u8 }}
                fn small(x: u8) -> u8 {{ x }}
                fn unused() {{}}
                proptest! {{
                    #[test]
                    fn check(x in {strategy}, y: u8) {{
                        prop_assert_eq!(x, x);
                        let _ = (y, Small {{ v: 0 }});
                    }}
                }}
            }}"
        );
        let found = dead(&code);
        assert!(names_only(&found, &expected), "{strategy}: {found:?}");
    }
}

#[test]
fn what_an_include_in_test_code_may_use_is_every_declaration_of_that_code() {
    // The included text may build a type, call a method, read a field; a
    // namesake outside the test code is judged as without it.
    for include in [
        "include!(\"a.inc\");",
        "#[test] fn t() { include!(\"a.inc\"); }",
        "#[test] fn t() { assert_eq!(include!(\"a.inc\"), 1); }",
    ] {
        let code = format!(
            "fn helper() {{}}
            #[cfg(test)]
            mod t {{
                struct X {{ v: u8 }}
                impl X {{ fn get(&self) -> u8 {{ 1 }} }}
                fn make() -> X {{ X {{ v: 1 }} }}
                fn helper() {{}}
                {include}
            }}"
        );
        let found = dead(&code);
        assert!(names_only(&found, &["helper"]), "{include}: {found:?}");
        // The namesake outside stays uncalled, not used by tests only.
        assert!(found[0].contains("never called"), "{include}: {found:?}");
    }
}

#[test]
fn an_include_in_test_code_inside_production_code_may_use_that_code() {
    // A test-only block, method or arm of a production function, and an
    // `include!` spelled raw or under another name.
    for code in [
        "#[cfg(test)] fn helper() -> u8 { 1 }\npub fn work() { #[cfg(test)] { assert_eq!(include!(\"a.inc\"), 1); } }",
        "#[cfg(test)] struct Data { v: u8 }\npub fn work() { #[cfg(test)] { assert_eq!(include!(\"a.inc\"), 1); } }",
        "pub struct S;\nimpl S { #[cfg(test)] fn check() { include!(\"a.inc\"); } }\n#[cfg(test)] fn helper() {}",
        "pub fn work() { match 0 { #[cfg(test)] 0 => include!(\"a.inc\"), _ => () } }\n#[cfg(test)] fn helper() {}",
        "#[cfg(test)] mod t { fn helper() {} #[test] fn test() { r#include!(\"a.inc\"); } }",
        "#[cfg(test)] mod t { use std::include as load; fn helper() {} #[test] fn test() { load!(\"a.inc\"); } }",
    ] {
        let found = dead(code);
        let about_the_test_code = |m: &&String| ["helper", "Data", "check"].iter().any(|n| m.contains(n));
        let wrong: Vec<&String> = found.iter().filter(about_the_test_code).collect();
        assert!(wrong.is_empty(), "{code}: {found:?}");
    }
}
