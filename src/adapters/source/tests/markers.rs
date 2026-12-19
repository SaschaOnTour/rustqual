//! Collecting `// qual:…` annotations: where each one counts from, and which
//! text is none.

use crate::adapters::source::markers::*;

// ── Multi-line qual:allow block tests ───────────────────────────

fn parsed_single(path: &str, source: &str) -> Vec<(String, String, syn::File)> {
    let syntax = syn::parse_file(source).expect("parse");
    vec![(path.to_string(), source.to_string(), syntax)]
}

/// Parse `source`, collect suppression markers, and return the (single)
/// suppression's effective line for `test.rs`.
fn single_suppression_line(source: &str) -> usize {
    let parsed = parsed_single("test.rs", source);
    let map = collect_suppression_lines(&parsed);
    let sups = map.get("test.rs").expect("file recorded");
    assert_eq!(sups.len(), 1, "exactly one suppression");
    sups[0].spot.line
}

#[test]
fn qual_allow_marker_line_follows_contiguous_comment_block() {
    // A `qual:allow` marker's effective line shifts to the LAST `//` line of
    // its contiguous comment block (so a rationale of any length may stand
    // between it and the item); a blank line
    // breaks the block and the marker stays on its own line. (label, source,
    // expected_line)
    let cases: &[(&str, &str, usize)] = &[
        (
            "contiguous 3-line block shifts to line 3",
            "// qual:allow(srp, god_struct) reason: \"rustqual false-positive LCOM4=2\"\n\
             // The struct's methods form one coherent data layer.\n\
             // See docs/rustqual-bugs.md.\n\
             #[derive(Default)]\n\
             pub struct Foo { x: i32, y: i32 }\n",
            3,
        ),
        (
            "blank line breaks the block; marker stays at line 1",
            "// qual:allow(srp, god_struct) reason: \"x\"\n\
             \n\
             #[derive(Default)]\n\
             pub struct Foo { x: i32 }\n",
            1,
        ),
    ];
    for (label, source, expected) in cases {
        assert_eq!(single_suppression_line(source), *expected, "case {label}");
    }
}

#[test]
fn qual_api_marker_also_honors_contiguous_block() {
    // `// qual:api` is a separate annotation but uses the same window
    // for matching — it must benefit from the same block-end shift.
    let source = "// qual:api\n\
                  // This is the public API entry point.\n\
                  // Keep this function stable.\n\
                  #[inline]\n\
                  pub fn entry() {}\n";
    let parsed = parsed_single("test.rs", source);
    let lines = collect_api_lines(&parsed);
    let file_lines = lines.get("test.rs").expect("file recorded");
    assert!(
        file_lines.iter().any(|spot| spot.line == 3),
        "api marker should be shifted to block-end line 3, got {:?}",
        file_lines
    );
}

#[test]
fn marker_inside_a_multiline_string_literal_is_not_collected() {
    // Test fixtures embed rustqual's own markers as *data*:
    //   let code = r#"
    //       // qual:api
    //       pub fn f() {}
    //   "#;
    // Scanning raw lines would treat that comment as a real marker on this
    // file, producing phantom annotations (and, once markers are verified,
    // phantom orphan findings) for source that is only a string.
    let source =
        "fn t() {\n    let code = r#\"\n        // qual:api\n        pub fn f() {}\n    \"#;\n}\n";
    let parsed = parsed_single("src/lib.rs", source);
    let lines = collect_api_lines(&parsed);
    assert!(
        lines.is_empty(),
        "a marker inside a string literal is data, not an annotation: {lines:?}"
    );
}

#[test]
fn real_marker_outside_a_literal_is_still_collected() {
    // Guard the other direction: the literal filter must not swallow the
    // markers that sit in ordinary comment position.
    let source = "// qual:api\npub fn real() {}\n\nfn t() {\n    let code = r#\"\n        // qual:api\n    \"#;\n}\n";
    let parsed = parsed_single("src/lib.rs", source);
    let lines = collect_api_lines(&parsed);
    assert_eq!(lines.len(), 1, "the real marker's file must be present");
    assert!(
        lines.values().any(|s| s.iter().any(|spot| spot.line == 1)),
        "line 1 is a genuine marker: {lines:?}"
    );
}

#[test]
fn marker_text_on_a_literal_closing_line_is_not_collected() {
    // The closing line of a fixture still carries string content before the
    // `"#`. `is_api_marker` matches by prefix, so `// qual:api example"#;`
    // looks like a marker although it is literal text — a line-set filter
    // cannot tell the two apart, only a column-aware one can.
    let source =
        "fn t() {\n    let code = r#\"\n        fn f() {}\n        // qual:api example\"#;\n}\n";
    let parsed = parsed_single("src/lib.rs", source);
    let lines = collect_api_lines(&parsed);
    assert!(
        lines.is_empty(),
        "marker text inside the literal's closing line is data: {lines:?}"
    );
}

#[test]
fn a_marker_trailing_real_code_is_not_an_annotation() {
    // Markers must own their line: `is_api_marker` matches only a trimmed line
    // that *starts* with the marker. A trailing `// qual:api` after code was
    // never an annotation — pinned here because it is exactly what makes the
    // column check safe: the only line that can both start with the marker and
    // sit inside a literal is fixture content.
    let source = "pub fn f() {\n    let s = \"x\"; // qual:api\n}\n";
    let parsed = parsed_single("src/lib.rs", source);
    assert!(
        collect_api_lines(&parsed).is_empty(),
        "a marker must be alone on its line to count"
    );
}

#[test]
fn marker_inside_a_nested_macro_group_literal_is_not_collected() {
    // `visit_macro` sees only the top-level token trees; a literal nested in a
    // brace/paren group (`fixture!({ r#"…"# })`) is invisible unless the walk
    // recurses, and its marker text would register as a real annotation.
    let source = "fn t() {\n    fixture!({ r#\"\n        // qual:api\n        pub fn f() {}\n    \"# });\n}\n";
    let parsed = parsed_single("src/lib.rs", source);
    assert!(
        collect_api_lines(&parsed).is_empty(),
        "a literal nested in a macro group is still data"
    );
}

#[test]
fn a_marker_in_any_kind_of_string_literal_is_text() {
    let marker = "// qual:api";
    for (open, close) in [
        ("\"", "\""),
        ("r#\"", "\"#"),
        ("b\"", "\""),
        ("br#\"", "\"#"),
        ("c\"", "\""),
    ] {
        let code = format!("pub fn f() {{\n    let _ = {open}\n{marker}\n{close};\n}}\n");
        let syntax = syn::parse_file(&code).unwrap();
        let found = collect_api_lines(&[("lib.rs".to_string(), code.clone(), syntax)]);
        assert!(found.is_empty(), "{code}");
    }
}
