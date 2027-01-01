//! A marker that stands twice above one item: the one nearer the item does
//! the work, the other is reported as a duplicate, never as stale or as
//! attached to nothing.

use crate::app::pipeline::run_analysis;
use crate::config::Config;
use crate::domain::findings::{OrphanKind, OrphanSuppression};

fn orphans(code: &str) -> Vec<OrphanSuppression> {
    let syntax = syn::parse_file(code).unwrap();
    let parsed = vec![("src/lib.rs".to_string(), code.to_string(), syntax)];
    run_analysis(parsed, &Config::default())
        .findings
        .orphan_suppressions
}

fn kinds(found: &[OrphanSuppression]) -> Vec<(usize, OrphanKind)> {
    found.iter().map(|o| (o.line, o.kind)).collect()
}

#[test]
fn a_qual_allow_twice_in_one_block_is_a_duplicate() {
    // Both stand in one comment block; the nearer one does the work.
    let code = "// qual:allow(complexity, magic_numbers) reason: \"one\"\n\
                // qual:allow(complexity, magic_numbers) reason: \"two\"\n\
                pub fn f(x: u32) -> u32 { if x > 1 { x * 4200 } else { 0 } }\n";
    let found = orphans(code);
    assert_eq!(kinds(&found), [(1, OrphanKind::Duplicate)], "{found:?}");
    let reason = found[0].reason.as_deref().unwrap_or("");
    assert!(reason.contains("again on line 2"), "{reason}");
}

#[test]
fn two_markers_of_different_targets_are_no_duplicates() {
    let code = "// qual:allow(complexity, magic_numbers) reason: \"one\"\n\
                // qual:allow(complexity, error_handling) reason: \"two\"\n\
                pub fn f(x: u32) -> u32 { if x > 1 { Some(x * 4200).unwrap() } else { 0 } }\n";
    assert_eq!(kinds(&orphans(code)), []);
}

#[test]
fn markers_above_two_statements_are_no_duplicates() {
    // A fragment marker is the one that works above a statement.
    let code = "pub fn f(x: u32) -> u32 {\n\
                // qual:allow(dry, fragment) reason: \"one\"\n\
                let a = x + 1;\n\
                // qual:allow(dry, fragment) reason: \"two\"\n\
                a * 2\n}\n";
    let found = orphans(code);
    assert!(
        found.iter().all(|o| o.kind != OrphanKind::Duplicate),
        "{found:?}"
    );
}

#[test]
fn two_blocks_around_an_attribute_of_a_statement_are_missed_known_limit() {
    // The nearer block's header is the statement, the farther one's the
    // attribute: no duplicate is reported, the farther marker only counts.
    let code = "pub fn f(x: u32) -> u32 {\n\
                // qual:allow(dry, fragment) reason: \"one\"\n\
                #[cfg(unix)]\n\
                // qual:allow(dry, fragment) reason: \"one\"\n\
                let a = x + 1;\n\
                a * 2\n}\n";
    let found = orphans(code);
    assert!(
        found.iter().all(|o| o.kind != OrphanKind::Duplicate),
        "{found:?}"
    );
}

#[test]
fn a_bare_marker_twice_is_a_duplicate_not_unattached() {
    // In one block, which gives both its last line; and in two blocks with an
    // attribute between them, where the nearer one does the work.
    let cases = [
        ("// {m}\n// {m}\npub fn f() {}\n", 2, "again above f"),
        ("// {m}\n#[inline]\n// {m}\npub fn f() {}\n", 1, "on line 3"),
    ];
    for marker in ["qual:api", "qual:test_helper"] {
        for (code, line, says) in cases {
            let found = orphans(&code.replace("{m}", marker));
            let what = format!("{marker} in {code:?}: {found:?}");
            assert_eq!(kinds(&found), [(line, OrphanKind::Duplicate)], "{what}");
            let reason = found[0].reason.as_deref().unwrap_or("");
            assert!(reason.contains(says), "{what}: {reason}");
        }
    }
}

#[test]
fn a_bare_marker_twice_above_nothing_is_unattached_once() {
    let found = orphans("// qual:api\n// qual:api\npub use std::fmt;\n");
    let mut found = kinds(&found);
    found.sort_by_key(|(_, kind)| *kind == OrphanKind::Duplicate);
    assert_eq!(found, [(1, OrphanKind::Stale), (2, OrphanKind::Duplicate)]);
}

#[test]
fn a_qual_allow_in_a_block_farther_from_the_item_is_a_duplicate() {
    let code = "// qual:allow(complexity, magic_numbers) reason: \"one\"\n\
                #[inline]\n\
                // qual:allow(complexity, magic_numbers) reason: \"two\"\n\
                pub fn f(x: u32) -> u32 { if x > 1 { x * 4200 } else { 0 } }\n";
    let found = orphans(code);
    assert_eq!(kinds(&found), [(1, OrphanKind::Duplicate)], "{found:?}");
    let reason = found[0].reason.as_deref().unwrap_or("");
    assert!(reason.contains("on line 3"), "{reason}");
}

#[test]
fn two_pins_of_one_target_are_no_duplicates() {
    // Which pin does the work depends on the value: the one below it
    // re-fires, so neither is "the same marker" as the other.
    let code = "// qual:allow(complexity, max_function_lines=3) reason: \"one\"\n\
                // qual:allow(complexity, max_function_lines=6) reason: \"two\"\n\
                pub fn f(x: u32) -> u32 {\n    let a = x + 1;\n    let b = a + 1;\n    let c = b + 1;\n    c\n}\n";
    let mut config = Config::default();
    config.complexity.max_function_lines = 2;
    let syntax = syn::parse_file(code).unwrap();
    let parsed = vec![("src/lib.rs".to_string(), code.to_string(), syntax)];
    let found = run_analysis(parsed, &config).findings.orphan_suppressions;
    assert!(
        found.iter().all(|o| o.kind != OrphanKind::Duplicate),
        "{found:?}"
    );
}

#[test]
fn markers_of_neighbouring_items_or_of_other_kinds_are_no_duplicates() {
    for code in [
        "// qual:api\npub fn a() {}\n// qual:api\npub fn b() {}\n",
        "// qual:api\n// qual:test_helper\npub fn a() {}\n",
        "// qual:allow(complexity, magic_numbers) reason: \"a\"\n\
         pub fn a(x: u32) -> u32 { x * 4200 }\n\
         // qual:allow(complexity, magic_numbers) reason: \"b\"\n\
         pub fn b(x: u32) -> u32 { x * 4200 }\n",
    ] {
        let found = orphans(code);
        assert!(
            found.iter().all(|o| o.kind != OrphanKind::Duplicate),
            "{code}: {found:?}"
        );
    }
}

#[test]
fn a_duplicate_is_shown_where_it_stands_not_where_its_block_ends() {
    // A marker or a comment below the two moves the end of their block.
    for below in ["// qual:api", "/// Keep this documentation", "// a comment"] {
        let code = format!(
            "// qual:allow(complexity, magic_numbers) reason: \"a\"\n\
             // qual:allow(complexity, magic_numbers) reason: \"b\"\n\
             {below}\n\
             pub fn q(x: u32) -> u32 {{ x * 4200 }}\n"
        );
        let found = orphans(&code);
        let duplicates = found.iter().filter(|o| o.kind == OrphanKind::Duplicate);
        let lines: Vec<usize> = duplicates.map(|o| o.line).collect();
        assert_eq!(lines.len(), 1, "{below}: {found:?}");
        assert!(lines[0] <= 2, "{below}: {found:?}");
    }
    let code = "// qual:api\n// qual:api\n// qual:api\npub fn q() {}\n";
    let found = orphans(code);
    let mut lines: Vec<usize> = found.iter().map(|o| o.line).collect();
    lines.sort();
    assert_eq!(lines, [2, 3], "{found:?}");
}

#[test]
fn a_bare_marker_twice_is_a_duplicate_with_test_quality_off() {
    for marker in ["qual:api", "qual:test_helper"] {
        let code = format!("// {marker}\n// {marker}\npub fn q() {{}}\n");
        let syntax = syn::parse_file(&code).unwrap();
        let parsed = vec![("src/lib.rs".to_string(), code.clone(), syntax)];
        let mut config = Config::default();
        config.test_quality.enabled = false;
        let found = run_analysis(parsed, &config).findings.orphan_suppressions;
        assert_eq!(
            kinds(&found),
            [(2, OrphanKind::Duplicate)],
            "{marker}: {found:?}"
        );
    }
}

#[test]
fn an_unsafe_marker_twice_is_a_duplicate() {
    let code = "// qual:api\n// qual:allow(unsafe)\n// qual:allow(unsafe)\n\
                pub fn f(x: &u8) -> u8 { unsafe { *std::ptr::from_ref(x) } }\n";
    let found = orphans(code);
    assert_eq!(kinds(&found), [(2, OrphanKind::Duplicate)], "{found:?}");
    assert_eq!(found[0].marker_spec(""), "qual:allow(unsafe)");
    let once = "// qual:api\n// qual:allow(unsafe)\n\
                pub fn f(x: &u8) -> u8 { unsafe { *std::ptr::from_ref(x) } }\n";
    assert_eq!(kinds(&orphans(once)), []);
}
