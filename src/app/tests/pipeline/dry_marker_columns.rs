//! A DRY marker ends with its item, on its last line too: an import, a
//! `match` or a fragment that stands behind the item on the same line is
//! another item's, and the marker excuses none of it.

use super::open_findings;
use crate::config::Config;

/// Whether the open findings of `code` hold one of `rule` and a stale marker.
fn open_and_stale(code: &str, rule: &str, config: Config) -> (bool, bool) {
    let found = open_findings(code, config);
    let open = found.iter().any(|(r, _)| r.contains(rule));
    let stale = found.iter().any(|(r, _)| r == "orphan");
    (open, stale)
}

fn config() -> Config {
    let mut config = Config::default();
    config.test_quality.enabled = false;
    config.duplicates.min_lines = 1;
    config.duplicates.min_tokens = 1;
    config.duplicates.min_statements = 3;
    config
}

#[test]
fn a_marker_excuses_no_import_behind_its_item() {
    let two = "// qual:allow(dry, wildcard_imports) reason: \"one\"\n\
               use std::cmp::*; use std::collections::*;\n\
               // qual:api\npub fn run() -> VecDeque<u8> { VecDeque::from([max(1, 2)]) }\n";
    assert_eq!(open_and_stale(two, "wildcard", config()), (true, false));
    let after_fn = "// qual:allow(dry, wildcard_imports) reason: \"first\"\n\
                    // qual:api\npub fn a() {} use std::cmp::*;\n\
                    // qual:api\npub fn run() -> u8 { max(1, 2) }\n";
    assert_eq!(open_and_stale(after_fn, "wildcard", config()), (true, true));
}

#[test]
fn a_marker_excuses_no_match_or_fragment_behind_its_item() {
    let matches = "pub enum E { A, B, C }\n\
         // qual:allow(dry, repeated_matches) reason: \"first\"\n\
         pub fn g() {} pub fn a(e: E) -> u8 { match e { E::A => 1, E::B => 0, E::C => 2 } }\n\
         pub fn b(e: E) -> u8 { match e { E::A => 2, E::B => 1, E::C => 0 } }\n\
         pub fn c(e: E) -> u8 { match e { E::A => 0, E::B => 2, E::C => 1 } }\n";
    assert_eq!(
        open_and_stale(matches, "repeated_match", config()),
        (true, true)
    );
    let body = "let a = x + 1; let b = a * 2; let c = b - 1; let d = c / 2;";
    let fragments = format!(
        "// qual:allow(dry, fragment) reason: \"first\"\n\
         pub fn g() {{}} pub fn f(x: i32) -> i32 {{ {body} d + x }}\n\
         pub fn b(x: i32) -> i32 {{ {body} d - x }}\n"
    );
    assert_eq!(
        open_and_stale(&fragments, "fragment", config()),
        (true, true)
    );
}
