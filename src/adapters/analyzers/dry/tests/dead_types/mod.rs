//! DRY-006: declarations nothing refers to.
//!
//! This file holds the shared fixture helpers and the base cases; the two
//! halves that grew their own shape live next to it — `reachability` (what
//! keeps a declaration alive, including cycles) and `exemptions` (the
//! attributes and markers that excuse one).

mod exemptions;
mod reachability;
mod test_namesakes;

use std::collections::HashSet;

use crate::adapters::analyzers::dry::dead_types::*;
use crate::adapters::analyzers::dry::usage::Usage;
use crate::adapters::shared::declared_type::TypeItemKind;

type Markers = crate::adapters::shared::marked_declaration::MarkerLines;

fn dead_types_in(
    parsed: &[(String, String, syn::File)],
    api: &Markers,
    test_helper: &Markers,
    cfg_test_files: &HashSet<String>,
) -> Vec<DeadTypeWarning> {
    let workspace =
        crate::adapters::shared::workspace::Workspace::with_tests(parsed, cfg_test_files);

    let usage = Usage::of(parsed, api, test_helper, &workspace);
    detect_dead_types(&usage)
}

fn detect(code: &str) -> Vec<DeadTypeWarning> {
    detect_with(code, &Markers::new(), &Markers::new(), &HashSet::new())
}

fn detect_with(
    code: &str,
    api_lines: &Markers,
    test_helper_lines: &Markers,
    cfg_test_files: &HashSet<String>,
) -> Vec<DeadTypeWarning> {
    let syntax = syn::parse_file(code).expect("fixture must parse");
    let parsed = vec![("src/lib.rs".to_string(), code.to_string(), syntax)];
    dead_types_in(&parsed, api_lines, test_helper_lines, cfg_test_files)
}

/// Detect over several `(path, code)` files, with `test_files` classified as
/// whole-file test code.
fn detect_files(files: &[(&str, &str)], test_files: &[&str]) -> Vec<DeadTypeWarning> {
    let parsed: Vec<_> = files
        .iter()
        .map(|(path, code)| {
            let syntax = syn::parse_file(code).expect("fixture must parse");
            (path.to_string(), code.to_string(), syntax)
        })
        .collect();
    let cfg_test_files: HashSet<String> = test_files.iter().map(|p| p.to_string()).collect();
    dead_types_in(&parsed, &Markers::new(), &Markers::new(), &cfg_test_files)
}

fn names(code: &str) -> Vec<String> {
    detect(code).into_iter().map(|w| w.name).collect()
}

fn markers(lines: &[usize]) -> Markers {
    let mut m = Markers::new();
    m.insert(
        "src/lib.rs".to_string(),
        lines
            .iter()
            .copied()
            .map(crate::report::test_support::marker_above)
            .collect(),
    );
    m
}

#[test]
fn a_declaration_nothing_refers_to_is_reported() {
    let found = detect("struct Orphan { field: u8 }");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name, "Orphan");
    assert_eq!(found[0].item, TypeItemKind::Struct);
    assert_eq!(found[0].kind, DeadTypeKind::Unused);
    assert_eq!(found[0].line, 1);
}

#[test]
fn a_referenced_declaration_is_not_reported() {
    assert!(names("struct Used; fn f(u: Used) {}").is_empty());
    assert!(names("const MAX: u8 = 1; fn f() -> u8 { MAX }").is_empty());
    assert!(names("type Alias = u8; fn f(a: Alias) {}").is_empty());
}

#[test]
fn a_declaration_used_only_from_a_macro_body_is_not_reported() {
    // The blind spot that would make macro-driven code look dead.
    assert!(names("struct Widget; fn f() { let _ = vec![Widget]; }").is_empty());
}

#[test]
fn a_declaration_used_only_from_tests_is_reported_as_test_only() {
    let found = detect(
        "pub struct Fixture;\n#[cfg(test)]\nmod tests { use super::Fixture; \
         fn t() { let _ = Fixture; } }",
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].kind, DeadTypeKind::TestOnly);
}

#[test]
fn an_unused_declaration_in_test_code_is_reported_as_unused() {
    // Dead code in a test is dead code; what tests use is what it is for, so
    // it is never "only used by tests".
    let found = detect("#[cfg(test)]\nmod tests { struct Fixture; }");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].kind, DeadTypeKind::Unused);
    let used = "#[cfg(test)]\nmod tests { struct Fixture; #[test] fn t() { let _ = Fixture; } }";
    assert!(names(used).is_empty(), "{:?}", detect(used));
}

#[test]
fn every_kind_carries_its_own_word_in_the_suggestion() {
    // The message has to name what it found — "const `MAX` is never used"
    // reads very differently from "struct `Foo` is never used".
    let found = detect("struct S; const C: u8 = 1;");
    let words: HashSet<&str> = found.iter().map(|w| w.item.label()).collect();
    assert_eq!(words, ["struct", "const"].into_iter().collect());
    let struct_finding = found.iter().find(|w| w.name == "S").expect("S reported");
    assert!(struct_finding.suggestion.contains("struct `S`"));
}

#[test]
fn a_constant_used_only_through_an_inline_format_arg_is_not_reported() {
    // The case that showed up on rustqual's own source: a const referenced
    // only as `format!("{PREFIX}…")`.
    let code = "const PREFIX: &str = \"x\";\nfn f(p: u8) -> String { format!(\"{PREFIX}{p}\") }";
    assert!(names(code).is_empty(), "{:?}", detect(code));
}

#[test]
fn a_declaration_in_a_test_function_is_not_reported() {
    // Without a `#[cfg(test)]` around it, as `euclid` writes its tests.
    let code = "pub struct Angle; #[test] fn lerp() { type A = Angle; const N: u8 = 1; let _: (A, [u8; N]); }";
    assert_eq!(names(code), ["Angle"]);
    let in_impl = "impl S { #[test] fn lerp() { struct Own; let _ = Own; } }";
    assert!(names(in_impl).is_empty());
}

#[test]
fn a_type_in_a_serde_string_is_used() {
    let code = |path: &str| {
        format!("pub struct Limits; fn f() {{ struct Port {{ #[serde(default = \"{path}\")] p: u8 }} let _: Port; }}")
    };
    assert!(names(&code("Limits::floor")).is_empty());
    assert_eq!(names(&code("floor")), ["Limits"]);
}

#[test]
fn a_declaration_in_a_test_file_is_judged_like_one_in_a_test_module() {
    // The whole-file classification runs through a different flag than the
    // `#[cfg(test)] mod` case: a fixture a test uses is fine, one nothing uses
    // is dead, and neither is "only used by tests".
    let code = "pub struct Fixture; pub struct Unused; fn build() -> Fixture { Fixture }";
    let found = detect_files(&[("tests/it.rs", code)], &["tests/it.rs"]);
    let unused: Vec<_> = found.iter().map(|w| (w.name.as_str(), w.kind)).collect();
    assert_eq!(unused, [("Unused", DeadTypeKind::Unused)]);
}

#[test]
fn a_production_type_used_only_from_a_test_file_is_test_only() {
    // The counterpart: the reference set splits by file too, not just by
    // `#[cfg(test)]` blocks.
    let files = [
        ("src/lib.rs", "pub struct Fixture;"),
        ("tests/it.rs", "fn build() -> Fixture { Fixture }"),
    ];
    let found = detect_files(&files, &["tests/it.rs"]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].kind, DeadTypeKind::TestOnly);
}

#[test]
fn every_declaration_kind_reaches_a_finding() {
    // `declared_types` proves all six kinds are collected; each also has its own
    // self-name-skip in the reference collector, so each needs to be seen
    // through the whole detector at least once.
    let found = detect(
        "struct S; enum E {} union U { a: u8 } type A = u8; \
         const C: u8 = 1; static T: u8 = 1;",
    );
    let kinds: HashSet<TypeItemKind> = found.iter().map(|w| w.item).collect();
    assert_eq!(kinds.len(), 6, "every kind must be reportable: {found:?}");
}

#[test]
fn a_type_used_only_from_a_cfg_test_function_is_test_only() {
    // The context switch has to happen on every attributed item, not just on
    // modules and impl blocks — otherwise the reference counts as production
    // use and no finding is produced at all.
    let found = detect("pub struct Fixture;\n#[cfg(test)]\nfn helper() { let _ = Fixture; }");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].kind, DeadTypeKind::TestOnly);
}

#[test]
fn a_type_used_only_from_a_doc_example_is_test_only() {
    // A doc example is code `cargo test` runs, so it is test code — the same
    // treatment `tests/**` gets. The remedy the message names is `qual:api`.
    let found =
        detect("pub struct Example;\n/// ```\n/// let _ = Example;\n/// ```\npub fn docs() {}");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].kind, DeadTypeKind::TestOnly);
}

#[test]
fn a_type_of_a_trybuild_input_is_not_judged() {
    let files = [
        ("src/lib.rs", "pub fn prod() {}"),
        ("tests/it.rs", "struct Unused;"),
        ("tests/ui/fail.rs", "struct Fixture { x: u8 }\nfn main() {}"),
    ];
    let found = detect_files(&files, &["tests/it.rs", "tests/ui/fail.rs"]);
    let names: Vec<&str> = found.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, ["Unused"]);
}

#[test]
fn a_type_an_unknown_attribute_carries_in_test_code_is_judged() {
    // A type is not called by a harness: an attribute on it gives no root.
    let found = detect_files(
        &[(
            "tests/it.rs",
            "#[derive(Debug)]\n#[serde(rename_all = \"camelCase\")]\nstruct Unused;",
        )],
        &["tests/it.rs"],
    );
    let names: Vec<&str> = found.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, ["Unused"]);
}
