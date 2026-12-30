//! Reading an `llvm-cov` JSON export: each function where it starts, each
//! line with the count `llvm-cov` gives it.

use std::collections::HashMap;

use crate::adapters::analyzers::tq::llvm_json::{parse_export, read_export, FileCoverage};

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
    let functions = &report["/w/src/lib.rs"].functions;
    assert_eq!(functions.len(), 2, "{functions:?}");
    assert_eq!(functions.get(&(3, 1)), Some(&2));
    assert_eq!(functions.get(&(3, 32)), Some(&0));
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

/// LCOV is no longer read: the error says what to write instead, so a run
/// that used to pass one does not lose its measurement unnoticed.
#[test]
fn an_lcov_report_is_an_error_naming_the_export() {
    let lcov = "TN:\nSF:src/lib.rs\nFN:1,q\nFNDA:1,q\nDA:1,1\nend_of_record\n";
    let why = parse_export(lcov).unwrap_err();
    assert!(why.contains("cargo llvm-cov --json"), "{why}");
    assert!(why.contains("LCOV"), "{why}");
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
    assert_eq!(data.functions.get(&(1, 1)), Some(&3));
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
    let report: HashMap<String, FileCoverage> = read_export(&path).unwrap();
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

/// A merged export can name one file in two `data` entries: its lines add
/// up, in either order, so a line that ran in either ran. Keeping the last
/// record's count reported a line that ran as untested (TQ-005).
#[test]
fn records_of_one_file_add_up_line_by_line() {
    let entry = |count: u64| {
        format!(
            r#"{{"files":[{{"filename":"/w/src/lib.rs","segments":[[2,1,{count},true,true,false]]}}],"functions":[]}}"#
        )
    };
    for (first, second) in [(3, 0), (0, 3)] {
        let export = format!(r#"{{"data":[{},{}]}}"#, entry(first), entry(second));
        let report = parse_export(&export).unwrap();
        let hits = &report["/w/src/lib.rs"].line_hits;
        assert_eq!(hits.get(&2), Some(&3), "{first} then {second}");
    }
}

/// `llvm-cov` counts columns in bytes: read against the source, a run
/// behind multi-byte text stands at the character it starts at, and a run
/// at a place the source does not have (a report of another version of the
/// file) is dropped, never kept at its byte column.
#[test]
fn a_report_is_read_in_characters_and_drops_what_the_source_lacks() {
    use crate::adapters::analyzers::tq::coverage_paths::read_report;
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    let source = "/* ääääääääääääääääääääääääää */ pub fn q() -> u8 { 1 }\n";
    let lib = dir.path().join("src/lib.rs");
    std::fs::create_dir_all(lib.parent().unwrap()).unwrap();
    std::fs::write(&lib, source).unwrap();
    let byte = source.find("pub fn q").unwrap() + 1;
    let character = source[..byte - 1].chars().count() + 1;
    let function = |line: usize, column: usize, count: u64| {
        format!(
            r#"{{"name":"probe::f{line}_{column}","count":{count},"filenames":["{}"],"regions":[[{line},{column},{line},{},{count},0,0,0]]}}"#,
            lib.display(),
            column + 1
        )
    };
    let export = format!(
        r#"{{"data":[{{"files":[{{"filename":"{}","segments":[]}}],"functions":[{},{},{}]}}]}}"#,
        lib.display(),
        function(1, byte, 1),
        function(1, 500, 0),
        function(9, 1, 0)
    );
    let path = dir.path().join("coverage.json");
    std::fs::write(&path, export).unwrap();
    let analysed = HashMap::from([("src/lib.rs", source)]);
    let report = read_report(&path, dir.path(), &analysed).unwrap();
    let functions = &report["src/lib.rs"].functions;
    assert_eq!(functions, &HashMap::from([((1, character), 1)]));
}

/// Whether a report measured the analysed `src/lib.rs`: only a run of one
/// of its functions is a measurement, a run of 0 included; lines alone are
/// none, and an export cut short is an error, not a silence.
#[test]
fn a_report_measures_a_file_by_the_runs_it_holds() {
    use crate::adapters::analyzers::tq::coverage_is_measured;
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    let source = "pub fn q() {}\n";
    let lib = dir.path().join("src/lib.rs");
    std::fs::create_dir_all(lib.parent().unwrap()).unwrap();
    std::fs::write(&lib, source).unwrap();
    let path = dir.path().join("coverage.json");
    let analysed = HashMap::from([("src/lib.rs", source)]);
    let measured = |functions: &str| {
        let export = format!(
            r#"{{"data":[{{"files":[{{"filename":"{0}","segments":[[1,1,1,true,true,false]]}}],"functions":{functions}}}]}}"#,
            lib.display()
        );
        std::fs::write(&path, export).unwrap();
        coverage_is_measured(&path, dir.path(), &analysed)
    };
    assert_eq!(measured("[]"), Ok(false), "lines alone");
    let never_ran = format!(
        r#"[{{"name":"probe::q","count":0,"filenames":["{}"],"regions":[[1,1,1,14,0,0,0,0]]}}]"#,
        lib.display()
    );
    assert_eq!(measured(&never_ran), Ok(true), "a run of 0");
    std::fs::write(&path, "{\"data\": [").unwrap();
    assert!(coverage_is_measured(&path, dir.path(), &analysed).is_err());
}
