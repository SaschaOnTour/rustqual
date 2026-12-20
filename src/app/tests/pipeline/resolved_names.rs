//! End to end with a SCIP index: findings, markers, and the word about an index
//! that does not fit.

use std::sync::Arc;

use crate::adapters::analyzers::dry::resolved::Resolved;
use crate::adapters::analyzers::dry::tests::resolved::indexed::indexed;
use crate::app::pipeline::run_analysis;
use crate::app::secondary::index_warning;
use crate::config::Config;
use crate::domain::findings::DryFindingKind;

/// What is said about the first file: dead items, and the stale markers.
fn said(b: &str, a: &str, with_index: bool) -> (Vec<DryFindingKind>, usize) {
    let code = indexed(&[("b/src/lib.rs", b), ("a/src/lib.rs", a)]);
    let mut config = Config::default();
    config.index = with_index.then(|| Arc::new(code.index));
    let result = run_analysis(code.parsed, &config);
    let in_b = result.findings.dry.into_iter();
    let in_b = in_b.filter(|f| f.common.file.starts_with('b'));
    let stale = result.findings.orphan_suppressions.len();
    (in_b.map(|f| f.kind).collect(), stale)
}

const OWN_LEN: &str = "fn ‹+len@a›() {} pub fn ‹+run@a›() { ‹len@a›() }";

#[test]
fn the_index_of_the_config_reaches_the_dead_code_check() {
    let b = "pub fn ‹+len@b›() {}";
    assert_eq!(said(b, OWN_LEN, false).0, []);
    assert_eq!(said(b, OWN_LEN, true).0, [DryFindingKind::DeadCodeUncalled]);
}

#[test]
fn a_call_of_a_namesake_does_not_spend_a_marker() {
    // One declaration of the name only, so that the names alone decide.
    let b = "// qual:api\npub fn ‹+len@b›() {}";
    let std_len = "pub fn ‹+run@a›(x: &str) { str::‹len=str/len().@core›(x) }";
    assert_eq!(said(b, std_len, false), (vec![], 1));
    assert_eq!(said(b, std_len, true), (vec![], 0));
    let b = "// qual:api\npub struct ‹+Error=Error#@b›;";
    let std_error = "pub fn ‹+run@a›(_: std::fmt::‹Error=fmt/Error#@core›) {}";
    assert_eq!(said(b, std_error, false), (vec![], 1));
    assert_eq!(said(b, std_error, true), (vec![], 0));
}

#[test]
fn a_marker_on_what_only_tests_use_is_not_spent_by_a_namesake() {
    let b = "// qual:api\npub fn ‹+len@b›() {}\n#[cfg(test)] mod t { #[test] fn ‹+t@b›() { super::‹len@b›() } }";
    let a = "pub fn ‹+run@a›(x: &str) { str::‹len=str/len().@core›(x) }";
    assert_eq!((said(b, a, false).1, said(b, a, true).1), (1, 0));
}

#[test]
fn a_marker_on_a_ring_is_not_spent_by_the_ring() {
    let b =
        "// qual:api\npub fn ‹+len@b›(n: u8) { ‹rest@b›(n) }\nfn ‹+rest@b›(n: u8) { ‹len@b›(n) }";
    assert_eq!(said(b, "", true).1, 0);
}

#[test]
fn a_marker_production_outgrew_is_still_reported() {
    let b = "// qual:api\npub fn ‹+len@b›() {}";
    let a = "pub fn ‹+run@a›() { b::‹len@b›() }";
    assert_eq!(said(b, a, true), (vec![], 1));
}

#[test]
fn an_index_that_does_not_fit_is_mentioned() {
    let resolved = |outdated: &[&str], fitting| {
        let mut resolved = Resolved::default();
        resolved.outdated = outdated.iter().map(|f| f.to_string()).collect();
        resolved.fitting = fitting;
        resolved
    };
    assert_eq!(index_warning(&resolved(&[], 3)), None);
    let outdated = index_warning(&resolved(&["a.rs", "b.rs"], 3)).expect("a warning");
    assert!(
        outdated.contains("2 file(s)") && outdated.contains("a.rs"),
        "{outdated}"
    );
    let foreign = index_warning(&resolved(&[], 0)).expect("a warning");
    assert!(foreign.contains("none of the analysed files"), "{foreign}");
}
