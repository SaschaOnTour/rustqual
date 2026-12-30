//! Reading an `llvm-cov` JSON export: each function where it starts, each
//! line with the count `llvm-cov` gives it for lcov.

use std::collections::HashMap;

use crate::adapters::analyzers::tq::lcov::{parse_lcov, LcovFileData};
use crate::adapters::analyzers::tq::llvm_json::parse_export;

/// An export of one file whose segments are `segments` and whose functions
/// are `functions`, both as JSON text.
fn export(segments: &str, functions: &str) -> String {
    format!(
        r#"{{"type":"llvm.coverage.json.export","version":"2.0.1","data":[{{"files":[{{"filename":"/w/src/lib.rs","segments":{segments}}}],"functions":{functions}}}]}}"#
    )
}

/// Each function starts at its earliest region of code in its own file;
/// an expansion, a region in another file or a skipped one is no start.
#[test]
fn a_function_starts_at_its_first_region_of_code() {
    let functions = r#"[
        {"name":"_RNvCs1_5probe3one","count":2,"filenames":["/w/src/lib.rs","/w/src/m.rs"],
         "regions":[[3,9,3,20,2,0,0,0],[2,1,2,4,2,1,0,0],[1,5,1,9,2,0,1,1],[2,7,2,8,0,0,0,2],[3,1,3,30,2,0,0,0]]},
        {"name":"_RNvCs1_5probe3two","count":0,"filenames":["/w/src/lib.rs"],
         "regions":[[3,32,3,50,0,0,0,0]]}
    ]"#;
    let report = parse_export(&export("[]", functions)).unwrap();
    let data = &report["/w/src/lib.rs"];
    let at = |symbol: &str| {
        data.functions
            .iter()
            .find(|((s, _, _), _)| s == symbol)
            .map(|((_, line, column), hits)| (*line, *column, *hits))
    };
    assert_eq!(at("_RNvCs1_5probe3one"), Some((Some(3), Some(1), 2)));
    assert_eq!(at("_RNvCs1_5probe3two"), Some((Some(3), Some(32), 0)));
}

/// The cases of `llvm-cov`'s `LineCoverageStats`, segment by segment:
/// `[line, column, count, has count, starts a region, is a gap]`.
#[test]
fn a_line_has_the_count_llvm_cov_gives_it() {
    let segments = r#"[
        [1,1,5,true,true,false],
        [2,5,3,true,true,false],
        [2,9,7,true,true,false],
        [2,12,5,true,false,false],
        [4,1,0,true,true,true],
        [5,1,0,false,true,false],
        [6,1,9,true,true,false],
        [6,3,0,false,false,false],
        [8,1,4,true,true,false]
    ]"#;
    let report = parse_export(&export(segments, "[]")).unwrap();
    let hits = &report["/w/src/lib.rs"].line_hits;
    let line = |n: usize| hits.get(&n).copied();
    // A region starting on it.
    assert_eq!(line(1), Some(5));
    // The largest of the regions starting on it and the one carried over.
    assert_eq!(line(2), Some(7));
    // No segment of its own: the last one above carries over.
    assert_eq!(line(3), Some(5));
    // A gap starts no region: what carries over from above counts.
    assert_eq!(line(4), Some(5));
    // A skipped region starting it: not mapped.
    assert_eq!(line(5), None);
    assert_eq!(line(6), Some(9));
    // Carried over from a segment without a count: not mapped.
    assert_eq!(line(7), None);
    assert_eq!(line(8), Some(4));
}

#[test]
fn an_export_that_is_no_json_is_an_error() {
    assert!(parse_export("{ not json").is_err());
    // `--summary-only` leaves out every function: no report of runs.
    let summary = r#"{"data":[{"files":[{"filename":"src/lib.rs","summary":{}}],"totals":{}}]}"#;
    assert!(parse_export(summary).is_err());
}

/// One function `probe::q` starting at 1:1 in `/w/src/lib.rs`, counted
/// `count` times, as one `data` entry.
fn data_entry(count: u64) -> String {
    format!(
        r#"{{"files":[{{"filename":"/w/src/lib.rs","segments":[]}}],"functions":[{{"name":"probe::q","count":{count},"filenames":["/w/src/lib.rs"],"regions":[[1,1,1,9,{count},0,0,0]]}}]}}"#
    )
}

/// Two records of one function at one place (an export of two objects)
/// add up: keeping the last one alone turned a run into "never ran".
#[test]
fn records_of_one_function_at_one_place_add_up() {
    let export = format!(r#"{{"data":[{},{}]}}"#, data_entry(3), data_entry(0));
    let report = parse_export(&export).unwrap();
    let data = &report["/w/src/lib.rs"];
    let key = ("probe::q".to_string(), Some(1), Some(1));
    assert_eq!(data.functions.get(&key), Some(&3));
}

/// A segment that resumes a region (has a count, starts none) gives its
/// line no count of its own: `llvm-cov` takes the one carried over.
#[test]
fn a_resumed_region_is_no_start_of_its_line() {
    let segments = r#"[[1,1,0,true,true,false],[2,5,9,true,true,false],[2,9,0,true,false,false],[3,1,9,true,false,false],[4,1,0,false,false,false]]"#;
    let export = format!(
        r#"{{"data":[{{"files":[{{"filename":"/w/src/lib.rs","segments":{segments}}}],"functions":[]}}]}}"#
    );
    let report = parse_export(&export).unwrap();
    let hits: &HashMap<usize, u64> = &report["/w/src/lib.rs"].line_hits;
    // Line 3 starts no region: the count carried from line 2's last segment.
    assert_eq!(hits.get(&3), Some(&0));
}

/// An export the writer indented or began with a newline is still JSON.
#[test]
fn an_export_after_blank_space_is_read_as_json() {
    let tmp = tempfile::TempDir::new().unwrap();
    let path = tmp.path().join("coverage.json");
    let export = format!("\n  {{\"data\":[{}]}}", data_entry(2));
    std::fs::write(&path, export).unwrap();
    let report: HashMap<String, LcovFileData> = parse_lcov(&path).unwrap();
    let data = &report["/w/src/lib.rs"];
    assert_eq!(data.functions.values().sum::<u64>(), 2);
}

/// `--ignore-filename-regex` takes a file out of `files` but leaves its
/// functions in `functions`: they are no part of the report.
#[test]
fn the_functions_of_a_file_the_export_leaves_out_are_left_out() {
    let functions = r#"[
        {"name":"probe::q","count":1,"filenames":["/w/src/lib.rs"],"regions":[[1,1,1,9,1,0,0,0]]},
        {"name":"probe::other::z","count":0,"filenames":["/w/src/other.rs"],"regions":[[2,1,2,9,0,0,0,0]]}
    ]"#;
    let report = parse_export(&export("[]", functions)).unwrap();
    assert!(report.contains_key("/w/src/lib.rs"));
    assert!(
        !report.contains_key("/w/src/other.rs"),
        "{:?}",
        report.keys()
    );
}
