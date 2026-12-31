//! DRY-007 and its markers, from the source to the result.

use super::{analysed_as, analysed_files};
use crate::app::pipeline::run_analysis;
use crate::config::Config;

/// How many fields are reported as unread, and how many markers as stale.
fn unread_and_stale(code: &str) -> (usize, usize) {
    let result = analysed_as("src/lib.rs", code);
    let stale = result.findings.orphan_suppressions.len();
    (result.summary.unread_field_warnings, stale)
}

/// A field only code outside reads, with markers on the type and on the field.
fn exported(on_type: &str, on_field: &str, body: &str) -> String {
    format!(
        "{on_type}\npub struct S {{\n{on_field}\npub x: u8,\n}}\n\
         // qual:api\npub fn run() -> S {{ S {{ x: 1 }} }}\n{body}"
    )
}

const API: &str = "// qual:api";

#[test]
fn a_marker_that_excuses_an_unread_field_is_not_spent() {
    assert_eq!(unread_and_stale(&exported("", "", "")), (1, 0));
    assert_eq!(unread_and_stale(&exported(API, "", "")), (0, 0));
    assert_eq!(unread_and_stale(&exported("", API, "")), (0, 0));
}

#[test]
fn one_on_a_field_production_reads_is() {
    let reader = "// qual:api\npub fn get(s: S) -> u8 { s.x }";
    assert_eq!(unread_and_stale(&exported("", API, reader)), (0, 1));
    assert_eq!(unread_and_stale(&exported(API, "", reader)), (0, 1));
}

/// By its name alone nobody can tell whether the field is read: anything may
/// compare the type, or the one that is read is another `x`.
#[test]
fn one_on_a_field_nobody_is_known_to_read_is_not() {
    let derived = format!("{API}\n#[derive(PartialEq)]");
    let of_type = exported(&derived, "", "");
    let of_field = exported("#[derive(PartialEq)]", API, "");
    let namesake = "pub struct O { pub x: u8 }\n// qual:api\npub fn get(o: O) -> u8 { o.x }";
    for code in [
        of_type,
        of_field,
        exported(API, "", namesake),
        exported("", API, namesake),
    ] {
        assert_eq!(unread_and_stale(&code), (0, 0), "{code}");
    }
}

/// Code outside cannot name it, so a marker for that code says nothing.
#[test]
fn one_on_a_private_field_never_applied() {
    for visibility in ["", "pub(crate) "] {
        let hide = |code: String| code.replace("pub x", &format!("{visibility}x"));
        assert_eq!(unread_and_stale(&hide(exported("", API, ""))), (0, 1));
        assert_eq!(unread_and_stale(&hide(exported(API, "", ""))).0, 1);
    }
    let variant = "pub enum S {\nA {\n// qual:api\nx: u8,\n}\n}\n\
                   // qual:api\npub fn run() -> S { S::A { x: 1 } }";
    assert_eq!(unread_and_stale(variant), (0, 0));
}

/// `S` is in use, so it is not what will be reported without the marker.
#[test]
fn a_marker_nobody_outside_can_need_says_what_follows() {
    let code = "mod inner {\n// qual:api\npub struct S { pub x: u8 }\n\
                // qual:api\npub fn run() -> S { S { x: 1 } }\n}\n\
                // qual:api\npub fn go() { inner::run(); }";
    let found = analysed_as("src/lib.rs", code).findings.orphan_suppressions;
    let of_type = found.iter().find(|o| o.line == 2).expect("the marker");
    let reason = of_type.reason.as_deref().unwrap_or_default();
    assert!(reason.contains("an unread-field finding"), "{reason}");
}

#[test]
fn the_finding_names_the_field_and_its_rule() {
    let result = analysed_as("src/lib.rs", &exported("", "", ""));
    let found = &result.findings.dry[0];
    assert_eq!(found.common.rule_id, "dry/unread_field/unread");
    let message = &found.common.message;
    assert!(
        message.starts_with("unread field: S.x — filled, but never read;"),
        "{message}"
    );
    assert_eq!(found.common.line, 4);
    assert_eq!(result.summary.unread_field_warnings, 1);
    assert_eq!(result.summary.total_findings(), 1);
    let [_, _, dry, ..] = result.summary.dimension_scores;
    assert!(dry < 1.0, "{dry}");
}

#[test]
fn a_marker_reaches_the_field_behind_its_attributes() {
    let on_field = "// qual:api\n#[serde(default)]";
    assert_eq!(unread_and_stale(&exported("", on_field, "")), (0, 0));
}

/// On the field or on the type, it excuses what only the tests read.
#[test]
fn a_test_helper_marker_speaks_for_the_tests() {
    const HELPER: &str = "// qual:test_helper";
    let test = "#[cfg(test)] mod t { #[test] fn t() { assert_eq!(super::run().x, 1); } }";
    assert_eq!(unread_and_stale(&exported("", "", test)), (1, 0));
    assert_eq!(unread_and_stale(&exported("", HELPER, test)), (0, 0));
    let on_type = format!("{HELPER}\n/// What it is.\n#[derive(Clone)]");
    let code = exported(&on_type, "/// What it is.\n/// And why.", test);
    assert_eq!(unread_and_stale(&code), (0, 0));
    assert_eq!(unread_and_stale(&exported("", HELPER, "")), (1, 0));
    let reader = "// qual:api\npub fn get(s: S) -> u8 { s.x }";
    assert_eq!(unread_and_stale(&exported("", HELPER, reader)), (0, 1));
    // Nobody reads `x`, which the marker does not excuse, and production uses `S`.
    assert_eq!(unread_and_stale(&exported(HELPER, "", "")), (1, 1));
}

#[test]
fn a_struct_of_a_test_file_is_judged_like_any_other() {
    let lib = "// qual:api\npub fn run() {}";
    let found = |read: &str| {
        let test = format!(
            "struct S {{ x: u8 }}\n#[test] fn t() {{ lib::run(); let s = S {{ x: 1 }}; {read} }}"
        );
        let result = analysed_files(&[("src/lib.rs", lib), ("tests/it.rs", &test)]);
        result.summary.unread_field_warnings
    };
    assert_eq!(found("assert!(go(s));"), 1);
    assert_eq!(found("assert_eq!(s.x, 1);"), 0);
}

#[test]
fn a_struct_of_a_trybuild_input_is_not_judged() {
    let lib = "// qual:api\npub fn run() {}";
    let input = "struct Fixture { x: u8 }\nfn main() { let _ = Fixture { x: 1 }; }";
    let result = analysed_files(&[("src/lib.rs", lib), ("tests/ui/fail.rs", input)]);
    assert_eq!(result.summary.unread_field_warnings, 0);
}

#[test]
fn the_check_can_be_switched_off() {
    let code = exported("", "", "");
    let found = |switch_off: fn(&mut Config)| {
        let mut config = Config::default();
        switch_off(&mut config);
        let file = syn::parse_file(&code).unwrap();
        let parsed = vec![("src/lib.rs".to_string(), code.clone(), file)];
        run_analysis(parsed, &config).summary.unread_field_warnings
    };
    assert_eq!(found(|_| {}), 1);
    assert_eq!(found(|c| c.duplicates.detect_unread_fields = false), 0);
    assert_eq!(found(|c| c.duplicates.enabled = false), 0);
}

/// A type is told from another on its line by where its name stands: a dead
/// one there does not take the fields of a live one along, and a marker on
/// the one excuses only its own fields.
#[test]
fn types_on_one_line_keep_their_fields_apart() {
    let live = "// qual:api\npub fn run() -> S { S { x: 1 } }\n";
    let same_line = format!("pub struct D {{ y: u8 }} pub struct S {{ pub x: u8 }}\n{live}");
    assert_eq!(unread_and_stale(&same_line).0, 1, "{same_line}");
    let marked =
        format!("// qual:api\npub struct M {{ pub y: u8 }} pub struct S {{ pub x: u8 }}\n{live}");
    assert_eq!(unread_and_stale(&marked), (1, 0), "{marked}");
}
