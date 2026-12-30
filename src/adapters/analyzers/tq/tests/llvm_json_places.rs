//! Reading an `llvm-cov` JSON export: the count from each segment's place
//! on, which TQ-005 asks where a piece of logic is evaluated.

use std::collections::HashMap;

use crate::adapters::analyzers::tq::llvm_json::{parse_export, FileCoverage};

/// One file's entry with `segments` alone.
fn with_segments(segments: &str) -> String {
    format!(
        r#"{{"files":[{{"filename":"/w/src/lib.rs","segments":[{segments}]}}],"functions":[{{"name":"q","count":1,"filenames":["/w/src/lib.rs"],"regions":[[1,1,1,2,1,0,0,0]]}}]}}"#
    )
}

/// The code from each segment on runs as often as it says, up to the next
/// one; nothing counts it before the first, after a segment without a
/// count, or in a gap between regions.
#[test]
fn a_place_runs_as_often_as_the_segment_before_it() {
    let segments = "[2,1,3,true,true,false],[2,10,0,true,true,false],[2,20,0,false,false,false],[3,1,5,true,false,true]";
    let export = format!(r#"{{"data":[{}]}}"#, with_segments(segments));
    let file = &parse_export(&export).unwrap()["/w/src/lib.rs"];
    for (at, count) in [
        ((1, 1), None),
        ((2, 1), Some(3)),
        ((2, 9), Some(3)),
        ((2, 10), Some(0)),
        ((2, 25), None),
        ((3, 4), None),
    ] {
        assert_eq!(file.count_at(at), count, "{at:?}");
    }
}

/// A file named in two entries runs at each place as often as both say,
/// in either order; where neither counts a place, nothing does.
#[test]
fn records_of_one_file_add_up_place_by_place() {
    let first = with_segments("[2,1,3,true,true,false],[2,20,0,false,false,false]");
    let second = with_segments(
        "[2,1,0,true,true,false],[2,10,2,true,true,false],[2,20,0,false,false,false]",
    );
    for (one, other) in [(&first, &second), (&second, &first)] {
        let export = format!(r#"{{"data":[{one},{other}]}}"#);
        let file = &parse_export(&export).unwrap()["/w/src/lib.rs"];
        assert_eq!(file.count_at((2, 5)), Some(3));
        assert_eq!(file.count_at((2, 12)), Some(5));
        assert_eq!(file.count_at((2, 25)), None);
    }
}

/// The places of a file are counted in characters like its runs; one place
/// the source does not have means a report of another version of the file,
/// and then no place is trusted (each counts up to the next): the lines'
/// counts are what is left.
#[test]
fn places_are_read_in_characters_and_all_dropped_for_one_the_source_lacks() {
    use super::llvm_json::read_beside;
    let source = "pub fn q(a: u8) -> u8 { /* äää */ a + 1 }\n";
    let byte = source.find("a + 1").unwrap() + 1;
    let character = source[..byte - 1].chars().count() + 1;
    let read = |segments: String| {
        let report = read_beside(source, |lib| {
            format!(
                r#"{{"data":[{{"files":[{{"filename":"{lib}","segments":[{segments}]}}],"functions":[{{"name":"q","count":1,"filenames":["{lib}"],"regions":[[1,1,1,2,1,0,0,0]]}}]}}]}}"#
            )
        });
        report.files["src/lib.rs"].places.clone()
    };
    let places = read(format!(
        "[1,1,1,true,true,false],[1,{byte},0,true,true,false]"
    ));
    assert_eq!(places, vec![((1, 1), Some(1)), ((1, character), Some(0))]);
    let foreign = read(format!(
        "[1,1,1,true,true,false],[1,{byte},0,true,true,false],[1,500,0,false,false,false]"
    ));
    assert_eq!(foreign, vec![]);
}

/// A segment whose count cannot be read counts nothing from its place on:
/// dropping it would stretch the zero before it over code it says nothing
/// of.
#[test]
fn a_segment_without_a_readable_count_counts_nothing() {
    let segments =
        r#"[2,1,0,true,true,false],[2,10,"many",true,true,false],[2,20,-1,true,true,false]"#;
    let export = format!(r#"{{"data":[{}]}}"#, with_segments(segments));
    let file = &parse_export(&export).unwrap()["/w/src/lib.rs"];
    assert_eq!(file.count_at((2, 5)), Some(0));
    assert_eq!(file.count_at((2, 12)), None);
    assert_eq!(file.count_at((2, 25)), None);
}

/// Nor does such a segment carry the zero of the line above onto its own
/// line: that line is not mapped.
#[test]
fn a_segment_without_a_readable_count_maps_no_line() {
    let segments =
        r#"[1,1,0,true,true,false],[2,1,"many",true,true,false],[3,1,0,false,false,false]"#;
    let export = format!(r#"{{"data":[{}]}}"#, with_segments(segments));
    let file = &parse_export(&export).unwrap()["/w/src/lib.rs"];
    assert_eq!(file.line_hits.get(&1), Some(&0));
    assert_eq!(file.line_hits.get(&2), None);
}

/// Code ran within a range where a place inside it, from its start up to
/// but not including its end, has a count above 0.
#[test]
fn a_run_within_a_range_is_one_starting_inside_it() {
    let segments = "[2,1,3,true,true,false],[2,10,0,true,true,false],[2,14,2,true,true,false],[2,20,0,false,false,false]";
    let export = format!(r#"{{"data":[{}]}}"#, with_segments(segments));
    let file = &parse_export(&export).unwrap()["/w/src/lib.rs"];
    assert!(file.runs_within((2, 10), (2, 15)));
    assert!(file.runs_within((2, 14), (2, 15)));
    assert!(!file.runs_within((2, 10), (2, 14)));
    assert!(!file.runs_within((2, 2), (2, 10)));
    assert!(!file.runs_within((2, 15), (3, 1)));
}

/// A function whose count cannot be read has no known run: a zero made up
/// for it would be a measured "never ran". Another instance at the same
/// place does not make up for it, since the sum is unknown.
#[test]
fn a_function_without_a_readable_count_has_no_run() {
    let function = |count: &str, line: usize| {
        format!(
            r#"{{"name":"f{line}","count":{count},"filenames":["/w/src/lib.rs"],"regions":[[{line},1,{line},2,1,0,0,0]]}}"#
        )
    };
    let functions = [
        function("1", 1),
        function("null", 2),
        function("-1", 3),
        function("\"1\"", 4),
        function("0", 5),
        function("2", 6),
        function("null", 6),
    ]
    .join(",");
    let export = format!(
        r#"{{"data":[{{"files":[{{"filename":"/w/src/lib.rs","segments":[]}}],"functions":[{functions},{{"name":"none","filenames":["/w/src/lib.rs"],"regions":[[7,1,7,2,1,0,0,0]]}}]}}]}}"#
    );
    let file = &parse_export(&export).unwrap()["/w/src/lib.rs"];
    let runs: HashMap<usize, Option<u64>> =
        file.functions.iter().map(|((l, _), n)| (*l, *n)).collect();
    let unknown = [2, 3, 4, 6, 7].map(|line| (line, None));
    let known = [(1, Some(1)), (5, Some(0))];
    assert_eq!(runs, HashMap::from_iter(known.into_iter().chain(unknown)));
}

/// Two records of one file under two spellings add up as one: an unknown
/// count in either leaves the sum unknown, never the other's zero.
#[test]
fn an_unknown_count_stays_unknown_when_records_add_up() {
    let record = |count: Option<u64>| FileCoverage {
        functions: HashMap::from([((1, 1), count)]),
        ..FileCoverage::default()
    };
    for (first, second) in [(None, Some(0)), (Some(0), None)] {
        let mut merged = record(first);
        merged.absorb(record(second));
        assert_eq!(merged.functions[&(1, 1)], None, "{first:?} then {second:?}");
    }
    let mut known = record(Some(1));
    known.absorb(record(Some(2)));
    assert_eq!(known.functions[&(1, 1)], Some(3));
}
