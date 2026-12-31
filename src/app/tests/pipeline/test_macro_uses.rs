//! What a test macro names is a use in test code: the strategies and the
//! configuration of `proptest!`, the helpers of `test_case`.

use crate::app::pipeline::run_analysis;
use crate::config::Config;
use crate::domain::findings::DryFindingKind;

/// The messages of the dead-code findings of `code` in `src/lib.rs`.
fn dead(code: &str) -> Vec<String> {
    let syntax = syn::parse_file(code).unwrap();
    let parsed = vec![("src/lib.rs".to_string(), code.to_string(), syntax)];
    let result = run_analysis(parsed, &Config::default());
    let is_dead = |kind: &DryFindingKind| {
        matches!(
            kind,
            DryFindingKind::DeadCodeUncalled
                | DryFindingKind::DeadCodeTestOnly
                | DryFindingKind::DeadTypeUnused
                | DryFindingKind::DeadTypeTestOnly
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
