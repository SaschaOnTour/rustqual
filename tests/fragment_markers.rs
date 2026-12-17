//! `qual:allow(dry, fragment)` markers as the whole pipeline sees them: a
//! marker that is needed must never be reported as stale.

use std::process::Command;

const MARKER: &str = "    // qual:allow(dry, fragment) reason: \"intended\"\n";

/// `above` puts a marker over the signature, three lines from the first
/// statement: it reaches that one only.
fn function(name: &str, calls: usize, marks: &[usize], above: bool) -> String {
    let head = if above {
        format!("{}#[inline]\n", MARKER.trim_start())
    } else {
        String::new()
    };
    let body: String = (0..calls)
        .map(|i| {
            format!(
                "{}    s.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);\n",
                if marks.contains(&i) { MARKER } else { "" }
            )
        })
        .collect();
    format!("{head}fn {name}(s: &mut Vec<u8>) {{\n{body}}}\n")
}

/// The `(fragments, orphan_suppressions)` reported for `code`.
fn report(code: &str) -> (usize, usize) {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    std::fs::write(dir.path().join("lib.rs"), code).unwrap();
    std::fs::write(
        dir.path().join("rustqual.toml"),
        "max_suppression_ratio = 1.0\n[duplicates]\nmin_lines = 100\ndetect_dead_code = false\n[srp]\nenabled = false\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_rustqual"))
        .args([".", "--no-fail", "--format", "json"])
        .current_dir(dir.path())
        .output()
        .expect("rustqual runs");
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let count = |key: &str| json[key].as_array().map_or(0, Vec::len);
    (count("fragments"), count("orphan_suppressions"))
}

#[test]
fn a_marker_at_each_overlapping_start_is_used_not_stale() {
    let three = function("b", 3, &[], false);
    // `a` holds four alike statements: two starts of a three-statement window.
    let one_marker = function("a", 4, &[], true) + &three;
    assert_eq!(report(&one_marker), (1, 0), "the second start is open");
    let two_markers = function("a", 4, &[1], true) + &three;
    assert_eq!(report(&two_markers), (0, 0), "both starts are marked");
}

/// A function over `pattern`, one statement per letter: a letter fixes the
/// length of the array, so equal letters are equal statements. Markers above
/// the statements at `marks`, and one above the signature if `header`; with
/// `multiline` each statement takes three lines.
fn lettered(name: &str, pattern: &str, marks: &[usize], header: bool, multiline: bool) -> String {
    let head = if header {
        format!("{}#[inline]\n", MARKER.trim_start())
    } else {
        String::new()
    };
    let body: String = pattern
        .chars()
        .enumerate()
        .map(|(i, letter)| {
            let items: Vec<String> = (0..8 + "XABCD".find(letter).unwrap())
                .map(|n| n.to_string())
                .collect();
            let array = format!("&[{}]", items.join(", "));
            let call = if multiline {
                format!("\n        {array},\n    ")
            } else {
                array
            };
            let marker = if marks.contains(&i) { MARKER } else { "" };
            format!("{marker}    s.extend_from_slice({call});\n")
        })
        .collect();
    format!("{head}fn {name}(s: &mut Vec<u8>) {{\n{body}}}\n")
}

#[test]
fn only_starts_with_the_whole_run_of_windows_count() {
    // `XXXAXX` at the second statement matches `XXXXAX` in its first window
    // only: it is no start of the six-statement fragment.
    let code = lettered("a", "XXXXAXXXXAX", &[5], true, false)
        + &lettered("b", "XXXXAX", &[], false, false);
    assert_eq!(report(&code), (0, 0));
}

#[test]
fn a_marker_in_the_middle_of_three_multiline_starts_is_used() {
    let b = lettered("b", "XXX", &[], false, true);
    let marked = |marks: &[usize]| report(&(lettered("a", "XXXXX", marks, true, true) + &b));
    assert_eq!(marked(&[1, 2]), (0, 0));
    assert_eq!(marked(&[2]).0, 1, "the middle start is open");
}

#[test]
fn a_third_copy_whose_pairs_are_all_excused_changes_nothing() {
    for pattern in ["ABCDXXXX", "ABCDXXXAXXX"] {
        let pair =
            lettered("a", pattern, &[0], false, false) + &lettered("b", pattern, &[], false, false);
        let with_third = pair.clone() + &lettered("c", "XXX", &[0], false, false);
        assert_eq!(report(&pair).0, report(&with_third).0, "{pattern}");
    }
}

/// The JSON report for `lib.rs` plus an optional `other.rs`.
fn json_of(code: &str, other: &str) -> serde_json::Value {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    std::fs::write(dir.path().join("lib.rs"), code).unwrap();
    if !other.is_empty() {
        std::fs::write(dir.path().join("other.rs"), other).unwrap();
    }
    std::fs::write(
        dir.path().join("rustqual.toml"),
        "max_suppression_ratio = 1.0\n[duplicates]\nmin_lines = 100\ndetect_dead_code = false\n[srp]\nenabled = false\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_rustqual"))
        .args([".", "--no-fail", "--format", "json"])
        .current_dir(dir.path())
        .output()
        .expect("rustqual runs");
    serde_json::from_slice(&output.stdout).unwrap()
}

fn lengths(json: &serde_json::Value) -> Vec<u64> {
    let groups = json["fragments"].as_array().cloned().unwrap_or_default();
    let mut found: Vec<u64> = groups
        .iter()
        .map(|g| g["statement_count"].as_u64().unwrap())
        .collect();
    found.sort();
    found
}

#[test]
fn a_copy_repeated_back_to_back_is_one_stretch_for_a_third_function() {
    let p = "XXXABX";
    let pair = lettered("a", &format!("{p}{p}"), &[0, p.len()], false, false)
        + &lettered("b", p, &[], false, false);
    assert_eq!(report(&pair), (0, 0));
    assert_eq!(
        report(&(pair + &lettered("c", "XXX", &[0], false, false))),
        (0, 0)
    );
}

#[test]
fn a_marker_between_two_real_starts_that_reaches_neither_is_stale() {
    for pattern in ["XAXA", "XAXAX"] {
        let code =
            lettered("a", pattern, &[1], false, true) + &lettered("b", "XAX", &[0], false, true);
        assert_eq!(report(&code).1, 1, "{pattern}");
    }
}

#[test]
fn a_marker_that_excuses_a_pair_through_the_run_behind_it_is_not_stale() {
    let p = "XAXXXBAXX";
    let code = lettered("a", &format!("{p}{p}"), &[0, 6, 9], false, true)
        + &lettered("b", p, &[], false, true)
        + &lettered("c", "XXX", &[0], false, false);
    assert_eq!(report(&code), (0, 0));
}

#[test]
fn a_marker_elsewhere_in_the_file_changes_no_other_finding() {
    let pair =
        lettered("a", "AXXXBCXXXD", &[], false, false) + &lettered("b", "AXXXD", &[], false, false);
    let other = lettered("e", "DBA", &[0], false, false);
    let without = json_of(
        &(pair.clone() + &lettered("d", "DBA", &[], false, false)),
        &other,
    );
    let with = json_of(&(pair + &lettered("d", "DBA", &[0], false, false)), &other);
    assert_eq!(lengths(&without), vec![4, 4]);
    assert_eq!(lengths(&with), lengths(&without));
    assert_eq!(
        with["summary"]["fragment_groups"],
        without["summary"]["fragment_groups"]
    );
}
