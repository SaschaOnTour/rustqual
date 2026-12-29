use super::*;

#[test]
fn test_detect_dead_code_empty() {
    let parsed = parse("");
    let warnings = dead_code_in(
        &parsed,
        &std::collections::HashMap::new(),
        &std::collections::HashMap::new(),
        &std::collections::HashSet::new(),
    );
    assert!(warnings.is_empty());
}

#[test]
fn test_uncalled_function_detected() {
    let code = r#"
        fn called_fn() { let x = 1; }
        fn caller() { called_fn(); }
        fn never_called() { let y = 2; }
    "#;
    let warnings = detect_unmarked(code);
    let uncalled = names_of_kind(&warnings, DeadCodeKind::Uncalled);
    assert!(
        uncalled.contains(&"never_called"),
        "never_called should be flagged as uncalled"
    );
    assert!(
        !uncalled.contains(&"called_fn"),
        "called_fn should not be flagged"
    );
}

#[test]
fn test_called_function_not_flagged() {
    let code = r#"
        fn helper() { let x = 1; }
        fn main() { helper(); }
    "#;
    let warnings = detect_unmarked(code);
    assert!(
        !warnings.iter().any(|w| w.function_name() == "helper"),
        "called function should not be flagged"
    );
}

#[test]
fn test_main_excluded_from_dead_code() {
    let code = "fn main() {}";
    let warnings = detect_unmarked(code);
    assert!(
        !warnings.iter().any(|w| w.function_name() == "main"),
        "main should never be flagged"
    );
}

#[test]
fn test_test_function_excluded() {
    let code = r#"
        #[test]
        fn test_something() { let x = 1; }
    "#;
    let warnings = detect_unmarked(code);
    assert!(
        !warnings
            .iter()
            .any(|w| w.function_name() == "test_something"),
        "test functions should be excluded"
    );
}

#[test]
fn test_trait_impl_excluded() {
    let code = r#"
        trait Foo { fn bar(&self); }
        struct S;
        impl Foo for S {
            fn bar(&self) {}
        }
    "#;
    let warnings = detect_unmarked(code);
    assert!(
        !warnings.iter().any(|w| w.function_name() == "bar"),
        "trait impl methods should be excluded"
    );
}

#[test]
fn test_allow_dead_code_excluded() {
    let code = r#"
        #[allow(dead_code)]
        fn intentionally_unused() { let x = 1; }
    "#;
    let warnings = detect_unmarked(code);
    assert!(
        !warnings
            .iter()
            .any(|w| w.function_name() == "intentionally_unused"),
        "Functions with #[allow(dead_code)] should be excluded"
    );
}

#[test]
fn test_test_only_function_detected() {
    let code = r#"
        fn helper() { let x = 1; }
        fn production() { let y = 2; }
        #[cfg(test)]
        mod tests {
            use super::*;
            #[test]
            fn test_it() { helper(); }
        }
    "#;
    let warnings = detect_unmarked(code);
    let test_only = names_of_kind(&warnings, DeadCodeKind::TestOnly);
    assert!(
        test_only.contains(&"helper"),
        "helper called only from tests should be flagged as test-only"
    );
}

#[test]
fn testonly_suggestion_mentions_qual_api_and_test_helper() {
    // The actionable path for integration-test helpers living in src/
    // is either `// qual:api` (if truly public) or `// qual:test_helper`
    // (if only the test binary uses them). The suggestion text must
    // mention both so the finding is self-documenting.
    let code = r#"
        pub fn helper() { let x = 1; }
        #[cfg(test)]
        mod tests {
            use super::helper;
            #[test]
            fn t() { helper(); }
        }
    "#;
    let warnings = detect_unmarked(code);
    let testonly = warnings
        .iter()
        .find(|w| w.kind == DeadCodeKind::TestOnly)
        .expect("helper should be flagged test-only");
    assert!(
        testonly.suggestion.contains("qual:api")
            && testonly.suggestion.contains("qual:test_helper"),
        "testonly suggestion should mention both escape hatches, got: {:?}",
        testonly.suggestion
    );
}

#[test]
fn test_dead_code_always_runs_when_called_directly() {
    // The detect_dead_code flag is checked by the pipeline caller, not by
    // detect_dead_code itself (to maintain IOSP Integration compliance).
    let code = r#"
        fn never_called() { let x = 1; }
    "#;
    let mut config = Config::default();
    config.duplicates.detect_dead_code = false;
    let warnings = detect_unmarked(code);
    assert!(
        !warnings.is_empty(),
        "detect_dead_code runs regardless — pipeline guards the config flag"
    );
}

#[test]
fn test_method_call_detected() {
    let code = r#"
        struct S;
        impl S {
            fn helper(&self) { let x = 1; }
            fn caller(&self) { self.helper(); }
        }
    "#;
    let warnings = detect_unmarked(code);
    assert!(
        !warnings.iter().any(|w| w.function_name() == "helper"),
        "Method called via self.helper() should not be flagged"
    );
}

#[test]
fn test_function_reference_as_call_argument() {
    let code = r#"
        fn some_fn(x: i32) -> i32 { x + 1 }
        fn caller() {
            let items = vec![1, 2, 3];
            let _: Vec<_> = items.into_iter().map(some_fn).collect();
        }
    "#;
    let warnings = detect_unmarked(code);
    assert!(
        !warnings.iter().any(|w| w.function_name() == "some_fn"),
        "Function passed as argument to map() should be detected as called"
    );
}

#[test]
fn test_function_reference_as_method_argument() {
    let code = r#"
        fn process(x: i32) { let _ = x; }
        fn caller() {
            let items = vec![1, 2, 3];
            items.iter().for_each(process);
        }
    "#;
    let warnings = detect_unmarked(code);
    assert!(
        !warnings.iter().any(|w| w.function_name() == "process"),
        "Function passed as argument to for_each() should be detected as called"
    );
}

#[test]
fn test_qualified_function_reference_as_argument() {
    let code = r#"
        mod report {
            pub fn print_item(x: &i32) { let _ = x; }
        }
        fn caller() {
            let items = vec![1, 2, 3];
            items.iter().for_each(report::print_item);
        }
    "#;
    let warnings = detect_unmarked(code);
    assert!(
        !warnings.iter().any(|w| w.function_name() == "print_item"),
        "Qualified function reference (module::fn) should be detected as called"
    );
}

#[test]
fn test_qualified_call_detected() {
    let code = r#"
        struct Config;
        impl Config {
            fn load() -> Self { Config }
        }
        fn main() { let c = Config::load(); }
    "#;
    let warnings = detect_unmarked(code);
    assert!(
        !warnings.iter().any(|w| w.function_name() == "load"),
        "Config::load() should be detected as called"
    );
}
