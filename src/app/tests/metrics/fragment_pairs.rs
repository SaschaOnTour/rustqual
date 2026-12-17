//! `qual:allow(dry, fragment)` on fragments that overlap or nest: a marker
//! speaks for the pairs it sits on, whichever longer or shorter group they
//! surface in. Built from source and read the way the pipeline reads it, since
//! what matters is where windows start and where a marker's window ends.
//! Each letter is one statement: equal letters are equal statements.

use super::*;
use crate::adapters::analyzers::dry::fragments::detect_fragments;
use crate::adapters::analyzers::dry::token_threshold::TestCode;
use crate::config::sections::DuplicatesConfig;

const MARKER: &str = "    // qual:allow(dry, fragment) reason: \"intended\"\n";

/// A function over `letters`, with a marker before the statements at `marks`,
/// and one above its signature if `above`.
fn function(name: &str, letters: &str, marks: &[usize], above: bool) -> String {
    let head = if above {
        MARKER.trim_start().to_string() + "#[inline]\n"
    } else {
        String::new()
    };
    let body: String = letters
        .chars()
        .enumerate()
        .map(|(i, c)| {
            format!(
                "{}    s.m{c}();\n",
                if marks.contains(&i) { MARKER } else { "" }
            )
        })
        .collect();
    format!("{head}fn {name}(s: &mut S) {{\n{body}}}\n")
}

/// The fragment groups of the files, with the markers in them applied.
fn marked_groups(files: &[(&str, &str)]) -> Vec<FragmentGroup> {
    let parsed: Vec<_> = files
        .iter()
        .map(|(path, code)| {
            let syntax = syn::parse_file(code).expect("parse failed");
            (path.to_string(), code.to_string(), syntax)
        })
        .collect();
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
    let sups = crate::adapters::source::filesystem::collect_suppression_lines(&parsed);
    mark_dry_suppressions(&mut groups, &sups);
    groups
}

/// The first lines of the fragment groups of `code` no marker excuses.
fn open(code: &str) -> Vec<Vec<usize>> {
    marked_groups(&[("lib.rs", code)])
        .iter()
        .filter(|g| !g.suppressed)
        .map(|g| g.entries.iter().map(|e| e.start_line).collect())
        .collect()
}

#[test]
fn a_pair_covered_by_a_longer_match_stays_covered_when_a_third_copy_joins() {
    let pair = function("a", "ABCDEFG", &[0], false) + &function("b", "ABCDEFG", &[], false);
    assert!(open(&pair).is_empty());
    for tail in ["ABC", "EFG"] {
        let code = pair.clone() + &function("c", tail, &[0], false);
        assert!(open(&code).is_empty(), "{tail}");
    }
}

#[test]
fn the_third_copy_without_its_own_marker_is_still_reported() {
    let code = function("a", "ABCDEFG", &[0], false)
        + &function("b", "ABCDEFG", &[], false)
        + &function("c", "EFG", &[], false);
    assert!(!open(&code).is_empty());
}

#[test]
fn a_longer_marked_match_does_not_cover_a_shifted_copy_beyond_it() {
    // `a` repeats the last statement of the shared run once more.
    for with_third in [false, true] {
        let mut code =
            function("a", "ABCDXXXX", &[0], false) + &function("b", "ABCDXXX", &[], false);
        if with_third {
            code += &function("c", "XXX", &[0], false);
        }
        assert!(!open(&code).is_empty(), "third copy: {with_third}");
        let three = function("a", "ABCDXXX", &[0], false) + &function("b", "ABCDXXX", &[], false);
        assert!(open(&three).is_empty());
    }
}

#[test]
fn every_overlapping_start_needs_a_marker_not_just_the_first_and_last() {
    let b = function("b", "XXX", &[], false);
    let c = function("c", "XAB", &[], false);
    let marked = |marks: &[usize]| open(&(function("a", "XXXXXAB", marks, true) + &b + &c));
    assert!(!marked(&[]).is_empty());
    assert!(!marked(&[2]).is_empty(), "start 1 is out of reach");
    assert!(marked(&[1, 2]).is_empty());
}

#[test]
fn a_marker_must_reach_the_overlapping_start_and_the_report_points_there() {
    let b = function("b", "XXX", &[], false);
    // The marker above the signature reaches the first start only.
    let code = function("a", "XXXX", &[], true) + &b;
    let groups = open(&code);
    assert_eq!(groups.len(), 1, "{groups:?}");
    let first_start = code.lines().position(|l| l.contains("s.mX")).unwrap() + 1;
    assert_eq!(groups[0][0], first_start + 1, "points at the open start");
}

#[test]
fn a_gap_of_comment_lines_after_the_marker_counts_as_one_block() {
    let b = function("b", "XXX", &[], false);
    let a = function("a", "XXXX", &[0], false);
    let comments = a.replace(MARKER, &format!("{MARKER}    //\n    //\n"));
    let blanks = a.replace(MARKER, &format!("{MARKER}\n\n"));
    assert!(open(&(comments + &b)).is_empty());
    assert!(!open(&(blanks + &b)).is_empty());
}

#[test]
fn a_used_marker_is_recorded_under_the_file_it_sits_in() {
    // `a` has a marker too, but it sits above statements the run does not reach
    // back to: only the marker in `b` excuses the pair.
    let a = function("a", "DDDDABC", &[0], false);
    let b = function("b", "ABC", &[0], false);
    let groups = marked_groups(&[("a.rs", &a), ("b.rs", &b)]);
    assert_eq!(groups.len(), 1);
    assert!(groups[0].suppressed);
    let used: Vec<&str> = groups[0]
        .used_markers
        .iter()
        .map(|m| m.0.as_str())
        .collect();
    assert_eq!(used, vec!["b.rs"]);
}
