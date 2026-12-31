//! A group of copies is one group however its places fall: two groups in the
//! same functions on the same lines stay two, and one place a group holds
//! twice is still its own partner. Partners are named by their function.

use super::identity::{ai_entries, project};
use super::run;

const FRAGMENTS: &str = "[test_quality]\nenabled = false\n\
                         [duplicates]\nmin_lines = 1\nmin_tokens = 1\nmin_statements = 3\n";
const RUN_A: &str = "let a = x + 1; let b = a * 2; let c = b - 1; let d = c / 2;";
const RUN_B: &str = "let p = x * x; let q = p + 4; let r = q % 13; let s = r * p; let t = s / 3;";

/// The statement counts of the fragment groups `json` lists, sorted.
fn fragment_sizes(dir: &std::path::Path) -> Vec<u64> {
    let json: serde_json::Value = serde_json::from_str(&run(dir, &["--format", "json"])).unwrap();
    let groups = json["fragments"].as_array().cloned().unwrap_or_default();
    let mut sizes: Vec<u64> = groups
        .iter()
        .filter_map(|g| g["statement_count"].as_u64())
        .collect();
    sizes.sort_unstable();
    sizes
}

/// `left` and `right` share two fragments, each on one line per function:
/// both groups have the same function and line on each side, and both are
/// listed, in `json` and `html`.
#[test]
fn two_groups_in_the_same_functions_and_lines_stay_apart() {
    let lib = format!(
        "pub fn left(x: i32) -> i32 {{ {RUN_A} assert!(d > 1); {RUN_B} t + x }}\n\
         pub fn right(x: i32) -> i32 {{ {RUN_A} if d == 1 {{ return 7; }} {RUN_B} t - x }}\n"
    );
    let dir = project(&lib, FRAGMENTS);
    assert_eq!(fragment_sizes(dir.path()), [4, 5]);
    let html = run(dir.path(), &["--format", "html"]);
    assert!(html.contains("<strong>Fragment 2</strong>"), "{html}");
}

/// A fragment twice on one line of `left` and once in `right`: each finding
/// in `left` names the other copy in `left` as a partner, besides `right`.
#[test]
fn a_fragment_twice_on_one_line_is_its_own_partner() {
    let lib = format!(
        "pub fn left(x: i32) -> i32 {{ {RUN_A} assert!(d > 1); {RUN_A} d + x }}\n\
         pub fn right(x: i32) -> i32 {{ {RUN_A} d - x }}\n"
    );
    let dir = project(&lib, FRAGMENTS);
    let found = ai_entries(dir.path(), "fragment", 1);
    let left: Vec<&str> = found
        .iter()
        .filter(|(f, _)| f == "left")
        .map(|(_, d)| d.as_str())
        .collect();
    // Each names the other place on line 1, told apart by its column.
    let expected = [
        "4 stmts also in left (src/lib.rs:1:106), right (src/lib.rs:2:31)",
        "4 stmts also in left (src/lib.rs:1:30), right (src/lib.rs:2:31)",
    ];
    assert_eq!(left, expected, "{found:?}");
}

/// Partners on one line are told apart by their names.
#[test]
fn a_partner_is_named_by_its_function() {
    let lib = format!(
        "pub fn a(x: i32) -> i32 {{ {RUN_A} d + x }} pub fn c(x: i32) -> i32 {{ {RUN_B} t + x }}\n\
         pub fn b(x: i32) -> i32 {{ {RUN_A} d + x }} pub fn d(x: i32) -> i32 {{ {RUN_B} t + x }}\n"
    );
    let dir = project(&lib, FRAGMENTS);
    let found = ai_entries(dir.path(), "duplicate", 1);
    let expected = [
        ("a".to_string(), "exact with b (src/lib.rs:2:8)".to_string()),
        (
            "c".to_string(),
            "exact with d (src/lib.rs:2:102)".to_string(),
        ),
    ];
    assert_eq!(found, expected);
}
