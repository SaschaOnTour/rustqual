//! What the verdicts change in DRY-002 and DRY-006.

use super::indexed;
use crate::adapters::analyzers::dry::dead_code::{detect_dead_code, DeadCodeKind};
use crate::adapters::analyzers::dry::dead_types::{detect_dead_types, DeadTypeKind};
use crate::adapters::analyzers::dry::usage::Usage;
use crate::adapters::shared::cfg_test_files::collect_cfg_test_file_paths;
use crate::adapters::shared::marked_declaration::MarkerLines;
use crate::adapters::source::markers::{collect_api_lines, collect_test_helper_lines};

/// What is reported in `b/src/lib.rs`, with the index and without.
fn reported(b: &str, a: &str) -> [Vec<String>; 2] {
    let code = indexed(&[("b/src/lib.rs", b), ("a/src/lib.rs", a)]);
    let api: MarkerLines = collect_api_lines(&code.parsed);
    let helpers = collect_test_helper_lines(&code.parsed);
    let tests = collect_cfg_test_file_paths(&code.parsed);
    [Some(&code.index), None].map(|index| {
        let workspace =
            crate::adapters::shared::workspace::Workspace::with_tests(&code.parsed, &tests);

        let usage = Usage::of(&code.parsed, &api, &helpers, &workspace).with_index(index);
        let functions = detect_dead_code(&usage).into_iter().map(|w| {
            let kind = match w.kind {
                DeadCodeKind::Uncalled => "unused",
                DeadCodeKind::TestOnly => "tests",
            };
            (
                w.file,
                format!(
                    "{kind} {}",
                    w.qualified_name.rsplit("::").next().unwrap_or_default()
                ),
            )
        });
        let types = detect_dead_types(&usage).into_iter().map(|w| {
            let kind = match w.kind {
                DeadTypeKind::Unused => "unused",
                DeadTypeKind::TestOnly => "tests",
            };
            (w.file, format!("{kind} {}", w.name))
        });
        let in_b = functions
            .chain(types)
            .filter(|(file, _)| file.starts_with('b'));
        in_b.map(|(_, what)| what).collect()
    })
}

const OWN_LEN: &str = "fn ‹+len@a›() {} pub fn ‹+run@a›() { ‹len@a›(); ‹run@a›() }";
const OWN_T: &str = "pub struct ‹+T=T#@a›; pub fn ‹+run@a›(_: ‹T=T#@a›) { ‹run@a›(‹T=T#@a›) }";

#[test]
fn a_namesake_hides_nothing_any_more() {
    let tested = "#[cfg(test)] mod t { #[test] fn ‹+t@b›() { super::‹len@b›() } }";
    let tested_type = "#[cfg(test)] mod t { #[test] fn ‹+t@b›() { drop(super::‹T=T#@b›) } }";
    let cases = [
        ("pub fn ‹+len@b›() {}".to_string(), OWN_LEN, "unused len"),
        (
            format!("pub fn ‹+len@b›() {{}} {tested}"),
            OWN_LEN,
            "tests len",
        ),
        ("pub struct ‹+T=T#@b›;".to_string(), OWN_T, "unused T"),
        (
            format!("pub struct ‹+T=T#@b›; {tested_type}"),
            OWN_T,
            "tests T",
        ),
    ];
    for (b, a, expected) in cases {
        let [with, without] = reported(&b, a);
        assert_eq!(with, [expected], "{b}");
        assert!(without.is_empty(), "{b}: {without:?}");
    }
}

/// "Another item of this name" is only true where the names show a use the index
/// gives to something else.
#[test]
fn a_namesake_is_blamed_only_if_there_is_one() {
    let advice = |b: &str, a: &str| {
        let code = indexed(&[("b/src/lib.rs", b), ("a/src/lib.rs", a)]);
        let markers = MarkerLines::default();
        let tests = collect_cfg_test_file_paths(&code.parsed);
        let workspace =
            crate::adapters::shared::workspace::Workspace::with_tests(&code.parsed, &tests);
        let usage =
            Usage::of(&code.parsed, &markers, &markers, &workspace).with_index(Some(&code.index));
        let functions = detect_dead_code(&usage).into_iter();
        let functions = functions.map(|w| (w.file, w.suggestion));
        let types = detect_dead_types(&usage).into_iter();
        let types = types.map(|w| (w.file, w.suggestion));
        let mut in_b = functions
            .chain(types)
            .filter(|(file, _)| file.starts_with('b'));
        in_b.next().expect("a finding").1
    };
    let example = "/// ```\n/// b::len();\n/// b::T;\n/// ```\npub fn ‹+run@a›() { ‹run@a›() }";
    for (b, a, expected) in [
        ("pub fn ‹+len@b›() {}", OWN_LEN, true),
        ("pub struct ‹+T=T#@b›;", OWN_T, true),
        ("pub fn ‹+len@b›() {}", example, false),
        ("pub struct ‹+T=T#@b›;", example, false),
        ("pub fn ‹+len@b›() {}", "", false),
        (
            "pub fn ‹+len@b›() {}",
            "#[cfg(test)] mod t { fn ‹+len@a›() {} #[test] fn ‹+t@a›() { ‹len@a›() } }",
            true,
        ),
    ] {
        let advice = advice(b, a);
        assert_eq!(
            advice.contains("its name is in use"),
            expected,
            "{b} {a}: {advice}"
        );
    }
    // Used by a test, its hint speaks of production alone: the test's call
    // is a use outside the item.
    let b = "pub fn ‹+len@b›() {}\n#[cfg(test)] mod t { #[test] fn ‹+t=t/t().@b›() { super::‹len@b›() } }";
    let advice = advice(b, OWN_LEN);
    assert!(advice.contains("only called from test code"), "{advice}");
    assert!(
        advice.contains("no production use of this item"),
        "{advice}"
    );
}

#[test]
fn what_is_excused_stays_excused() {
    for b in [
        "// qual:api\npub fn ‹+len@b›() {}",
        "#[allow(dead_code)] pub fn ‹+len@b›() {}",
        "#[no_mangle] pub fn ‹+len@b›() {}",
        "impl ‹Own=Own#@b› for X { fn ‹+len@b›() {} }",
        "// qual:test_helper\npub fn ‹+len@b›() {}\n#[cfg(test)] mod t { #[test] fn ‹+t@b›() { super::‹len@b›() } }",
    ] {
        assert!(reported(b, OWN_LEN)[0].is_empty(), "{b}");
    }
    for b in [
        "// qual:api\npub struct ‹+T=T#@b›;",
        "#[allow(dead_code)] pub struct ‹+T=T#@b›;",
    ] {
        assert!(reported(b, OWN_T)[0].is_empty(), "{b}");
    }
}

#[test]
fn where_the_index_is_silent_the_names_decide() {
    let in_a_macro = "macro_rules! m { () => { b::len() } } pub fn run() { m!() }";
    let [with, without] = reported("pub fn ‹+len@b›() {}", in_a_macro);
    assert_eq!((with, without), (vec![], vec![]));
    let never_named = reported("pub fn len() {}", "");
    assert_eq!(never_named, [["unused len"], ["unused len"]]);
}

#[test]
fn a_ring_is_still_a_ring() {
    let ring = "pub fn ‹+ping@b›() { ‹pong@b›() } pub fn ‹+pong@b›() { ‹ping@b›() }";
    let expected = vec!["unused ping".to_string(), "unused pong".to_string()];
    assert_eq!(reported(ring, ""), [expected.clone(), expected]);
    let types =
        "pub struct ‹+P=P#@b›(Option<Box<‹Q=Q#@b›>>); pub struct ‹+Q=Q#@b›(Option<Box<‹P=P#@b›>>);";
    let expected = vec!["unused P".to_string(), "unused Q".to_string()];
    assert_eq!(reported(types, ""), [expected.clone(), expected]);
}

#[test]
fn a_use_only_the_index_sees_counts() {
    let [with, without] = reported(
        "pub fn ‹+len@b›() {}",
        "#[call(‹len@b›)] pub fn ‹+run@a›() {}",
    );
    assert!(with.is_empty(), "{with:?}");
    assert_eq!(without, ["unused len"]);
}
