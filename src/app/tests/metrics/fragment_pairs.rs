//! `qual:allow(dry, fragment)` on fragments that overlap or nest: a marker
//! speaks for the pairs it sits on, whichever longer or shorter group they
//! surface in. Built from source, since what matters is where windows start.

use super::*;
use crate::adapters::analyzers::dry::fragments::detect_fragments;
use crate::adapters::analyzers::dry::token_threshold::TestCode;
use crate::config::sections::DuplicatesConfig;

const MARKER: &str = "    // qual:allow(dry, fragment) reason: \"intended\"\n";

/// `fn name` calling `s.m<k>()` for each `k` of `calls`, with the marker (and
/// `gap` comment lines after it) before the first statement if `marked`.
fn function(name: &str, calls: &[usize], marked: bool, gap: usize) -> String {
    let mark = if marked {
        MARKER.to_string()
    } else {
        String::new()
    };
    let filler = if marked {
        "    //\n".repeat(gap)
    } else {
        String::new()
    };
    let body: String = calls.iter().map(|k| format!("    s.m{k}();\n")).collect();
    format!("fn {name}(s: &mut S) {{\n{mark}{filler}{body}}}\n")
}

/// How many fragment groups of `code` no marker excuses.
fn unexcused(code: &str) -> usize {
    let syntax = syn::parse_file(code).expect("parse failed");
    let parsed = vec![("lib.rs".to_string(), code.to_string(), syntax)];
    let config = DuplicatesConfig {
        min_tokens: 1,
        min_lines: 1,
        min_statements: 3,
        ..DuplicatesConfig::default()
    };
    let test_code = TestCode {
        min_tokens: None,
        files: None,
    };
    let mut groups = detect_fragments(&parsed, &config, &test_code);
    let sups: Vec<Suppression> = code
        .lines()
        .enumerate()
        .filter(|(_, l)| l.contains("qual:allow"))
        .map(|(i, l)| {
            crate::adapters::suppression::qual_allow::parse_suppression(i + 1, l.trim()).unwrap()
        })
        .collect();
    mark_dry_suppressions(&mut groups, &[("lib.rs".to_string(), sups)].into());
    groups.iter().filter(|g| !g.suppressed).count()
}

const LONG: [usize; 7] = [1, 2, 3, 4, 5, 6, 7];

#[test]
fn a_pair_covered_by_a_longer_match_stays_covered_when_a_third_copy_joins() {
    let pair = function("a", &LONG, true, 0) + &function("b", &LONG, false, 0);
    assert_eq!(unexcused(&pair), 0);
    for tail in [&LONG[..3], &LONG[4..]] {
        let code = pair.clone() + &function("c", tail, true, 0);
        assert_eq!(unexcused(&code), 0, "{tail:?}");
    }
}

#[test]
fn the_third_copy_without_its_own_marker_is_still_reported() {
    let code = function("a", &LONG, true, 0)
        + &function("b", &LONG, false, 0)
        + &function("c", &LONG[4..], false, 0);
    assert!(unexcused(&code) > 0);
}

#[test]
fn an_unmarked_overlapping_start_keeps_the_fragment_reported() {
    // Four alike statements in `a` give two three-statement starts; the marker
    // reaches only the first.
    let a = function("a", &[1, 1, 1, 1], true, 2);
    let b = function("b", &[1, 1, 1], false, 0);
    assert!(unexcused(&(a + &b)) > 0);
}
