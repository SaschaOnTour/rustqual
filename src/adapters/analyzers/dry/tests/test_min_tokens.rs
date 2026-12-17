//! `[tests].min_tokens`: a separate token threshold for test code, applied to
//! duplicate functions and to fragments.

use std::collections::HashSet;

use crate::adapters::analyzers::dry::fragments::detect_fragments;
use crate::adapters::analyzers::dry::functions::detect_duplicates;
use crate::adapters::analyzers::dry::token_threshold::TestCode;
use crate::config::sections::DuplicatesConfig;

/// Above every fixture body in this file, and below it.
const HIGH: usize = 1000;
const LOW: usize = 5;

const BODY: &str = "{\n let a = 1;\n let b = a + 2;\n let c = b * a;\n }";

fn function(attrs: &str, name: &str) -> String {
    format!("{attrs} fn {name}() {BODY}\n")
}

fn pair(attrs: &str) -> String {
    function(attrs, "first") + &function(attrs, "second")
}

fn test_module_pair() -> String {
    format!("#[cfg(test)] mod tests {{ {} }}", pair(""))
}

fn parse(path: &str, code: &str) -> Vec<(String, String, syn::File)> {
    let syntax = syn::parse_file(code).expect("parse failed");
    vec![(path.to_string(), code.to_string(), syntax)]
}

fn config(min_tokens: usize) -> DuplicatesConfig {
    DuplicatesConfig {
        min_tokens,
        min_lines: 1,
        min_statements: 3,
        ignore_trait_impls: false,
        ..DuplicatesConfig::default()
    }
}

/// Whether (duplicate functions, fragments) are reported for `code`.
fn reported(code: &str, production: usize, tests: Option<usize>) -> (bool, bool) {
    let parsed = parse("src/lib.rs", code);
    let test_code = TestCode {
        min_tokens: tests,
        files: None,
    };
    (
        !detect_duplicates(&parsed, &config(production), &test_code).is_empty(),
        !detect_fragments(&parsed, &config(production), &test_code).is_empty(),
    )
}

#[test]
fn a_lower_test_threshold_admits_test_functions() {
    let code = test_module_pair();
    assert_eq!(reported(&code, HIGH, Some(LOW)), (true, true));
}

#[test]
fn a_higher_test_threshold_drops_test_functions() {
    let code = test_module_pair();
    assert_eq!(reported(&code, LOW, Some(HIGH)), (false, false));
}

#[test]
fn the_test_threshold_does_not_apply_to_production_functions() {
    assert_eq!(reported(&pair(""), HIGH, Some(LOW)), (false, false));
    assert_eq!(reported(&pair(""), LOW, Some(HIGH)), (true, true));
}

#[test]
fn unset_leaves_both_kinds_on_the_production_threshold() {
    for code in [pair(""), test_module_pair()] {
        assert_eq!(reported(&code, LOW, None), (true, true));
        assert_eq!(reported(&code, HIGH, None), (false, false));
    }
}

#[test]
fn a_production_test_pair_needs_each_side_to_meet_its_own_threshold() {
    let code = function("", "production") + &function("#[cfg(test)]", "test");
    assert_eq!(reported(&code, LOW, Some(LOW)), (true, true));
    assert_eq!(reported(&code, HIGH, Some(LOW)), (false, false));
    assert_eq!(reported(&code, LOW, Some(HIGH)), (false, false));
}

#[test]
fn test_attributes_classify_a_function_as_test_code() {
    for attr in ["#[test]", "#[tokio::test]", "#[rstest]", "#[cfg(test)]"] {
        assert_eq!(
            reported(&pair(attr), HIGH, Some(LOW)),
            (true, true),
            "{attr}"
        );
    }
}

#[test]
fn methods_of_a_cfg_test_impl_are_test_code() {
    let code = format!("struct S; #[cfg(test)] impl S {{ {} }}", pair(""));
    assert_eq!(reported(&code, HIGH, Some(LOW)), (true, true));
}

#[test]
fn a_cfg_test_method_is_test_code() {
    let code = format!("struct S; impl S {{ {} }}", pair("#[cfg(test)]"));
    assert_eq!(reported(&code, HIGH, Some(LOW)), (true, true));
}

#[test]
fn default_methods_of_a_cfg_test_trait_are_test_code() {
    // Duplicates only: the fragment collector does not scan trait bodies.
    let code = format!("#[cfg(test)] trait T {{ {} }}", pair(""));
    assert!(reported(&code, HIGH, Some(LOW)).0);
}

#[test]
fn test_scope_ends_with_the_item_that_opened_it() {
    let code = format!("#[cfg(test)] mod tests {{}}\n{}", pair(""));
    assert_eq!(reported(&code, HIGH, Some(LOW)), (false, false));
}

#[test]
fn a_whole_file_is_test_code_by_classification_not_by_path() {
    let classified = |path: &str, files: &[&str]| {
        let files: HashSet<String> = files.iter().map(|f| f.to_string()).collect();
        let parsed = parse(path, &pair(""));
        let test_code = TestCode {
            min_tokens: Some(LOW),
            files: Some(&files),
        };
        (
            !detect_duplicates(&parsed, &config(HIGH), &test_code).is_empty(),
            !detect_fragments(&parsed, &config(HIGH), &test_code).is_empty(),
        )
    };
    assert_eq!(
        classified("src/helpers.rs", &["src/helpers.rs"]),
        (true, true)
    );
    assert_eq!(classified("src/tests/helpers.rs", &[]), (false, false));
}

#[test]
fn a_cfg_test_default_method_is_test_code_and_its_scope_closes() {
    let marked = format!("trait T {{ {} }}", pair("#[cfg(test)]"));
    assert!(reported(&marked, HIGH, Some(LOW)).0);
    let siblings = format!(
        "trait T {{ {}{} }}",
        function("#[cfg(test)]", "test"),
        function("", "production")
    );
    assert!(!reported(&siblings, HIGH, Some(LOW)).0);
}

#[test]
fn test_classification_does_not_carry_over_to_the_next_file() {
    let test_file = parse("src/helpers.rs", &pair("")).remove(0);
    let production_file = parse("src/lib.rs", &pair("")).remove(0);
    let files: HashSet<String> = ["src/helpers.rs".to_string()].into();
    let test_code = TestCode {
        min_tokens: Some(LOW),
        files: Some(&files),
    };
    for parsed in [
        vec![test_file.clone(), production_file.clone()],
        vec![production_file, test_file],
    ] {
        let duplicates = detect_duplicates(&parsed, &config(HIGH), &test_code);
        let fragments = detect_fragments(&parsed, &config(HIGH), &test_code);
        let mut touched: Vec<&str> = duplicates
            .iter()
            .flat_map(|g| g.entries.iter().map(|e| e.file.as_str()))
            .chain(
                fragments
                    .iter()
                    .flat_map(|g| g.entries.iter().map(|e| e.file.as_str())),
            )
            .collect();
        touched.dedup();
        assert_eq!(touched, ["src/helpers.rs"]);
        assert_eq!((duplicates.len(), fragments.len()), (1, 1));
    }
}

/// Bodies of local items only: nothing to compare, so nothing to report.
const ITEMS_ONLY: &str = "fn x() { fn a() {} fn b() {} fn c() {} }\n\
                          fn y() { struct A; struct B; struct C; }\n";

#[test]
fn bodies_without_tokens_are_never_alike_whatever_the_threshold() {
    assert_eq!(reported(ITEMS_ONLY, 0, Some(0)), (false, false));
}

#[test]
fn a_zero_threshold_still_reports_real_copies() {
    let code = pair("");
    assert_eq!(reported(&code, 0, Some(0)), (true, true));
}
