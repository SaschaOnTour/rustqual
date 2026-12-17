//! Collecting `qual:allow` / `iosp:allow` markers from source text.

use crate::adapters::source::filesystem::collect_suppression_lines;
use crate::findings::Suppression;
use std::collections::HashMap;

// ── Suppression tests (new syntax) ──────────────────────────────

/// The suppressions collected from `source`, read as the file `test.rs`.
fn suppressions_in(source: &str) -> HashMap<String, Vec<Suppression>> {
    let syntax = syn::parse_file(source).unwrap();
    let parsed = vec![("test.rs".to_string(), source.to_string(), syntax)];
    collect_suppression_lines(&parsed)
}

#[test]
fn test_collect_suppression_bare_qual_allow_is_ignored() {
    // Bare `// qual:allow` (no dimension) is silently dropped by the
    // parser — there's no global-suppress feature, every suppression
    // must target a named dimension.
    let source = "// qual:allow\nfn foo() {}";
    let result = suppressions_in(source);
    let sups = result.get("test.rs").cloned().unwrap_or_default();
    assert!(
        sups.is_empty(),
        "bare qual:allow must not produce a Suppression, got {sups:?}"
    );
}

#[test]
fn test_collect_suppression_qual_allow_iosp() {
    let source = "// qual:allow(iosp)\nfn foo() {}";
    let result = suppressions_in(source);
    let sups = &result["test.rs"];
    assert_eq!(sups[0].dimensions.len(), 1);
    assert_eq!(sups[0].dimensions[0], crate::findings::Dimension::Iosp);
}

#[test]
fn test_collect_suppression_qual_allow_with_reason() {
    let source = "// qual:allow(iosp) reason: \"syn pattern\"\nfn foo() {}";
    let result = suppressions_in(source);
    let sups = &result["test.rs"];
    assert_eq!(sups[0].reason.as_deref(), Some("syn pattern"));
}

#[test]
fn test_collect_suppression_old_iosp_allow_still_works() {
    let source = "// iosp:allow\nfn foo() {}";
    let result = suppressions_in(source);
    assert!(result.contains_key("test.rs"));
    let sups = &result["test.rs"];
    assert_eq!(sups[0].dimensions.len(), 1);
    assert_eq!(sups[0].dimensions[0], crate::findings::Dimension::Iosp);
}

#[test]
fn test_collect_suppression_old_iosp_allow_with_reason() {
    let source = "// iosp:allow justified reason\nfn foo() {}";
    let result = suppressions_in(source);
    assert!(result.contains_key("test.rs"));
}

#[test]
fn test_collect_suppression_no_match() {
    let source = "// normal comment\nfn foo() {}";
    let result = suppressions_in(source);
    assert!(result.is_empty());
}

#[test]
fn test_collect_suppression_multiple() {
    let source = "// qual:allow(srp, god_struct) reason: \"x\"\nfn foo() {}\n// qual:allow(iosp)\nfn bar() {}";
    let result = suppressions_in(source);
    assert!(result.contains_key("test.rs"));
    assert_eq!(result["test.rs"].len(), 2);
}
