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
