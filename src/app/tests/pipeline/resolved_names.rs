//! End to end with a SCIP index: findings, markers, and the word about an index
//! that does not fit.

use std::sync::Arc;

use crate::adapters::analyzers::dry::resolved::Resolved;
use crate::adapters::analyzers::dry::tests::resolved::indexed::indexed;
use crate::app::pipeline::run_analysis;
use crate::app::secondary::index_warning;
use crate::config::Config;
use crate::domain::findings::{DryFindingKind, TqFinding};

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
    let unknown = index_warning(&resolved(&[], 0)).expect("a warning");
    assert!(unknown.contains("none of the analysed files"), "{unknown}");
    let mut foreign = resolved(&["a.rs"], 3);
    foreign.foreign = vec!["other.scip".to_string()];
    let foreign = index_warning(&foreign).expect("a warning");
    assert!(foreign.contains("other.scip"), "{foreign}");
}

#[test]
fn a_dead_namesake_does_not_stand_for_the_one_in_use() {
    let b =
        "mod one { pub fn ‹+len=one/len().@b›() {} }\nmod two { pub fn ‹+len=two/len().@b›() {} }";
    let a = "fn main() { b::one::‹len=one/len().@b›() }";
    // In the same line of another file.
    let c = "pub fn ‹+len@c›() {}";
    let code = indexed(&[
        ("b/src/lib.rs", b),
        ("a/src/main.rs", a),
        ("c/src/lib.rs", c),
    ]);
    let mut config = Config::default();
    config.index = Some(std::sync::Arc::new(code.index));
    let found = run_analysis(code.parsed, &config).findings;
    let untested = found
        .test_quality
        .iter()
        .filter(|f| f.common.rule_id == "tq/untested");
    let place = |f: &TqFinding| (f.common.file.clone(), f.common.line);
    let untested: Vec<_> = untested.map(place).collect();
    assert_eq!(untested, [("b/src/lib.rs".to_string(), 1)]);
}

#[test]
fn the_summary_says_whether_the_index_is_used() {
    let is_unused = |outdated: &[&str]| {
        let mut code = indexed(&[("b/src/lib.rs", OWN_LEN)]);
        code.index.outdated = outdated.iter().map(|f| f.to_string()).collect();
        let mut config = Config::default();
        config.index = Some(Arc::new(code.index));
        run_analysis(code.parsed, &config).summary.index_not_used
    };
    assert!(!is_unused(&[]));
    assert!(is_unused(&["b/src/lib.rs"]));
}

/// Two functions of one name on one line are told apart by their column: a
/// call of the one does not keep the other alive (`f` in `n` is dead).
#[test]
fn namesakes_on_one_line_are_told_apart_by_the_index() {
    let modules = "pub mod m { pub fn ‹+f=m/f().@b›() {} } pub mod n { pub fn ‹+f=n/f().@b›() {} }";
    let run = "// qual:api\npub fn ‹+run@b›() { m::‹f=m/f().@b›() }";
    // Columns count characters on both sides: an `ü` before the second one
    // shifts bytes, not characters.
    for between in [" ", "\n", " /* ü */ "] {
        let modules = modules.replace("} } pub mod n", &format!("}} }}{between}pub mod n"));
        let b = format!("{modules}\n{run}");
        let code = indexed(&[("b/src/lib.rs", b.as_str()), ("a/src/lib.rs", "")]);
        let mut config = Config::default();
        config.index = Some(Arc::new(code.index));
        let result = run_analysis(code.parsed, &config);
        let dead: Vec<(usize, Option<usize>, String)> = result
            .findings
            .dry
            .iter()
            .filter(|f| f.kind == DryFindingKind::DeadCodeUncalled)
            .map(|f| {
                (
                    f.common.line,
                    f.common.column,
                    f.function().unwrap_or_default().to_string(),
                )
            })
            .collect();
        assert_eq!(dead.len(), 1, "{b}: {dead:?}");
        assert_eq!(dead[0].2, "n::f", "{b}: {dead:?}");
    }
}

/// What `index` resolves in `parsed`, with no test files, no fields and
/// nothing declared in question.
fn resolved_alone(
    index: &crate::adapters::source::scip::ScipIndex,
    parsed: &[(String, String, syn::File)],
) -> Resolved {
    let workspace = crate::adapters::shared::workspace::Workspace::by_paths(parsed);
    let no_tests = Default::default();
    Resolved::of(
        index,
        (parsed, &no_tests),
        &Default::default(),
        &[],
        &workspace,
    )
}

#[test]
fn a_crate_the_index_does_not_know_is_named() {
    // The index knows `a` only: what `b` uses is judged by names, which is
    // said, though the index is used.
    let code = indexed(&[("a/src/lib.rs", "pub fn ‹+run@a›() {}")]);
    let mut parsed = code.parsed;
    let source = "pub fn other() {}".to_string();
    let syntax = syn::parse_file(&source).unwrap();
    parsed.push(("b/src/lib.rs".to_string(), source, syntax));
    let resolved = resolved_alone(&code.index, &parsed);
    assert_eq!(resolved.unindexed_roots, ["b/src/lib.rs"]);
    assert_eq!(index_warning(&resolved), None);
    let note = crate::app::secondary::index_note(&resolved).expect("a note");
    assert!(
        note.contains("b/src/lib.rs") && note.contains("1 crate"),
        "{note}"
    );
}

#[test]
fn a_fixture_package_of_the_tests_needs_no_index() {
    // A project inside `tests/` is an input of the tests, not judged: that the
    // index does not know it is no news.
    let code = indexed(&[("src/lib.rs", "pub fn ‹+run@a›() {}")]);
    let mut parsed = code.parsed;
    let source = "pub fn other() {}".to_string();
    let syntax = syn::parse_file(&source).unwrap();
    parsed.push(("tests/fixtures/proj/src/lib.rs".to_string(), source, syntax));
    let resolved = resolved_alone(&code.index, &parsed);
    assert!(
        resolved.unindexed_roots.is_empty(),
        "{:?}",
        resolved.unindexed_roots
    );
}

#[test]
fn with_an_index_what_only_a_helper_uses_is_test_only() {
    // The index answers by the uses of the helper files as those of tests.
    let files = [
        ("b/src/lib.rs", "pub fn ‹+len@b›() {}"),
        ("h/src/lib.rs", "pub fn ‹+fixture@h›() { b::‹len@b›() }"),
        ("a/src/lib.rs", "pub fn ‹+run@a›() {}"),
        ("a/tests/it.rs", "#[test] fn ‹+t@a›() { h::‹fixture@h›() }"),
    ];
    let kinds_in_b = |helper_paths: &[&str]| {
        let code = indexed(&files);
        let mut config = Config::default();
        config.tests.helper_paths = helper_paths.iter().map(|p| p.to_string()).collect();
        config.compile();
        config.index = Some(Arc::new(code.index));
        let result = run_analysis(code.parsed, &config);
        let in_b = result.findings.dry.into_iter();
        let in_b = in_b.filter(|f| f.common.file.starts_with('b'));
        in_b.map(|f| f.kind).collect::<Vec<_>>()
    };
    assert_eq!(kinds_in_b(&[]), []);
    assert_eq!(kinds_in_b(&["h/**"]), [DryFindingKind::DeadCodeTestOnly]);
}

#[test]
fn a_ring_of_helpers_is_dead_with_an_index_as_without() {
    // What a helper file (`[tests] helper_paths`) refers to is a test's
    // use to the index, the references of the ring to itself included.
    let lib = "pub mod support;\n// qual:api\npub fn ‹+run@b›() {}";
    let support = "pub fn ‹+a@b›() { ‹b@b›() }\npub fn ‹+b@b›() { ‹a@b›() }\n\
                   pub struct ‹+A=A#@b›(Box<‹B=B#@b›>);\npub struct ‹+B=B#@b›(Option<Box<‹A=A#@b›>>);";
    for with_index in [false, true] {
        let code = indexed(&[("b/src/lib.rs", lib), ("b/src/support.rs", support)]);
        let mut config = Config::default();
        config.index = with_index.then(|| Arc::new(code.index));
        config.tests.helper_paths = vec!["b/src/support.rs".into()];
        config.compile();
        let result = run_analysis(code.parsed, &config);
        let kinds: Vec<(String, DryFindingKind)> = result
            .findings
            .dry
            .into_iter()
            .map(|f| (f.common.message, f.kind))
            .collect();
        let dead = |kind| kinds.iter().filter(|(_, k)| *k == kind).count();
        assert_eq!(kinds.len(), 4, "{with_index}: {kinds:?}");
        assert_eq!(
            dead(DryFindingKind::DeadCodeUncalled),
            2,
            "{with_index}: {kinds:?}"
        );
        assert_eq!(
            dead(DryFindingKind::DeadTypeUnused),
            2,
            "{with_index}: {kinds:?}"
        );
    }
}

#[test]
fn what_a_test_reaches_through_a_helper_file_is_alive_with_an_index_as_without() {
    let lib = "pub mod support;\n// qual:api\npub fn ‹+run@b›() {}\n\
               #[test] fn ‹+check@b›() { support::‹ping@b›(); support::‹outer@b›(); \
               support::‹walk@b›(2); assert_eq!(support::‹fixture@b›().‹v=Fx#v.@b›, 1); }";
    let support = "pub fn ‹+ping@b›() { ‹pong@b›() }\npub fn ‹+pong@b›() { ‹ping@b›() }\n\
                   pub fn ‹+outer@b›() { ‹inner@b›() }\nfn ‹+inner@b›() {}\n\
                   pub fn ‹+walk@b›(‹n=›: u8) { if ‹n=› > 0 { ‹walk@b›(‹n=› - 1) } }\n\
                   pub struct ‹+Fx=Fx#@b› { pub ‹+v=Fx#v.@b›: u8 }\n\
                   pub fn ‹+fixture@b›() -> ‹Fx=Fx#@b› { ‹Fx=Fx#@b› { ‹v=Fx#v.@b›: 1 } }";
    for with_index in [false, true] {
        let code = indexed(&[("b/src/lib.rs", lib), ("b/src/support.rs", support)]);
        let mut config = Config::default();
        config.index = with_index.then(|| Arc::new(code.index));
        config.tests.helper_paths = vec!["b/src/support.rs".into()];
        config.compile();
        let result = run_analysis(code.parsed, &config);
        let messages: Vec<String> = result
            .findings
            .dry
            .into_iter()
            .map(|f| f.common.message)
            .collect();
        assert_eq!(messages, Vec::<String>::new(), "{with_index}");
    }
}

#[test]
fn a_name_in_code_no_build_has_is_no_open_place_for_the_index() {
    // The index knows nothing of `hidden`, and the text still holds it: the
    // place where `compute` stands there was taken out, so it leaves nothing
    // open, and the index's "nobody" stands (no use in a test either).
    let b = "pub fn ‹+compute@b›() {}\n\
             #[cfg(test)] mod t { #[cfg(any())] fn hidden() { let _ = \"🚀\"; crate::compute() } }";
    assert_eq!(said(b, "", true).0, [DryFindingKind::DeadCodeUncalled]);
    // Nor a name in a text there.
    let b = "pub const ‹+LIMIT=LIMIT.@b›: u8 = 1;\n\
             #[cfg(test)] mod t { #[cfg(any())] fn hidden() { let _ = format!(\"{LIMIT}\"); } }";
    assert_eq!(said(b, "", true).0, [DryFindingKind::DeadTypeUnused]);
}

#[test]
fn a_ring_of_test_helpers_is_missed_with_the_index_known_limit() {
    // The index sees the calls inside the ring and calls both used by
    // tests, which test code never is reported for. Letting the ring decide
    // instead reported helpers a test reaches through `include!` of a file
    // the index lists, a false finding; without the index the ring decides.
    let b = "#[cfg(test)] mod t {\n\
             fn ‹+first=t/first().@b›(n: u8) { if n > 0 { ‹second=t/second().@b›(n - 1) } }\n\
             fn ‹+second=t/second().@b›(n: u8) { ‹first=t/first().@b›(n) }\n\
             #[test] fn ‹+ok=t/ok().@b›() { assert!(true); }\n}";
    let dead = [
        DryFindingKind::DeadCodeUncalled,
        DryFindingKind::DeadCodeUncalled,
    ];
    assert_eq!(said(b, "", false).0, dead);
    assert_eq!(said(b, "", true).0, []);
    let used = b.replace("assert!(true)", "‹first=t/first().@b›(1)");
    assert_eq!(said(&used, "", true).0, []);
}

#[test]
fn an_example_in_the_doc_of_code_no_build_has_is_a_use_known_limit() {
    // `cargo test --doc` runs the examples of a `#[cfg(doctest)]` item, and
    // the index has nothing to say about a doc comment: an example counts
    // wherever it stands, also on code no build has (a missed finding).
    for cfg in ["doctest", "any()"] {
        let b = format!(
            "pub fn ‹+compute@b›() {{}}\n#[cfg({cfg})]\n/// ```\n/// compute();\n/// ```\npub fn hidden() {{}}"
        );
        assert_eq!(
            said(&b, "", true).0,
            [DryFindingKind::DeadCodeTestOnly],
            "{cfg}"
        );
    }
}
