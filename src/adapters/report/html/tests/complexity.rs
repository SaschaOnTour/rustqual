//! HTML complexity section: a row is shown when a finding concerns it, and its
//! issues are what is reported, not what is measured.
use crate::domain::findings::ComplexityFindingKind as Kind;
use crate::domain::FunctionPlace;
use crate::report::html::complexity::{build_complexity_data_view, format_complexity_section};
use crate::report::html::views::{
    HtmlComplexityDataView, HtmlComplexityFunctionRow, HtmlComplexityKey, HtmlComplexityView,
};

/// A row at `line` of `a.rs` with the number 42 on line 7, an unsafe block and an
/// `unwrap`.
fn row(name: &str, line: usize) -> HtmlComplexityFunctionRow {
    HtmlComplexityFunctionRow {
        qualified_name: name.into(),
        file: "a.rs".into(),
        line,
        place: place_of(name),
        cognitive: 20,
        cyclomatic: 12,
        max_nesting: 5,
        function_lines: 80,
        parameter_count: 0,
        limits: Default::default(),
        magic_numbers: vec![("42".into(), 7)],
        unsafe_blocks: 1,
        error_counts: [1, 0, 0, 0],
    }
}

/// Where the function of that name stands in these tests: a column of its
/// own for each name, whatever line its row is at.
fn place_of(name: &str) -> FunctionPlace {
    FunctionPlace::new("a.rs", 1, name.bytes().map(usize::from).sum())
}

fn key(function: &str, line: usize, kind: Kind) -> HtmlComplexityKey {
    HtmlComplexityKey {
        function_at: place_of(function),
        line,
        kind,
    }
}

fn rendered(keys: Vec<HtmlComplexityKey>, rows: Vec<HtmlComplexityFunctionRow>) -> String {
    let findings = HtmlComplexityView { flagged_keys: keys };
    format_complexity_section(&findings, &HtmlComplexityDataView { functions: rows })
}

#[test]
fn a_row_is_shown_when_a_finding_concerns_it() {
    let html = rendered(
        vec![key("shown_fn", 5, Kind::Cognitive)],
        vec![row("shown_fn", 5), row("other_line_fn", 99)],
    );
    assert!(html.contains("Complexity \u{2014} 1 Finding<"), "{html}");
    assert!(html.contains("shown_fn"), "{html}");
    assert!(!html.contains("other_line_fn"), "{html}");
}

/// A magic number is reported on its own line, which is in the function.
#[test]
fn a_magic_number_shows_the_function_it_is_in_and_no_other() {
    let mut clean = row("clean_fn", 3);
    clean.magic_numbers.clear();
    let html = rendered(
        vec![key("magic_fn", 7, Kind::MagicNumber)],
        vec![row("magic_fn", 1), clean],
    );
    assert!(html.contains("magic_fn"), "{html}");
    assert!(!html.contains("clean_fn"), "{html}");
    assert!(html.contains("magic: 42 (line 7)"), "{html}");
}

/// What is measured but excused, switched off or in a test is no issue.
#[test]
fn the_issues_are_what_is_reported() {
    let html = rendered(vec![key("f", 1, Kind::Unsafe)], vec![row("f", 1)]);
    assert!(html.contains("1 unsafe"), "{html}");
    assert!(!html.contains("magic"), "{html}");
    assert!(!html.contains("unwrap"), "{html}");
    let html = rendered(
        vec![
            key("f", 1, Kind::ErrorHandling),
            key("f", 7, Kind::MagicNumber),
        ],
        vec![row("f", 1)],
    );
    assert!(html.contains("magic: 42 (line 7); 1unwrap"), "{html}");
    let html = rendered(vec![key("f", 1, Kind::FunctionLength)], vec![row("f", 1)]);
    assert!(html.contains("<td>function length</td>"), "{html}");
}

/// Two limits one function exceeds are two findings, each named in its row.
#[test]
fn each_limit_a_function_exceeds_is_counted_and_named() {
    let keys = vec![key("f", 1, Kind::Cognitive), key("f", 1, Kind::Cyclomatic)];
    let html = rendered(keys, vec![row("f", 1)]);
    assert!(html.contains("Complexity \u{2014} 2 Findings"), "{html}");
    let named = "<td>cognitive complexity; cyclomatic complexity</td>";
    assert!(html.contains(named), "{html}");
    let html = rendered(vec![key("f", 1, Kind::NestingDepth)], vec![row("f", 1)]);
    assert!(html.contains("<td>nesting depth</td>"), "{html}");
}

/// An error-handling finding of another function on the line adds nothing.
#[test]
fn a_row_without_errors_lists_none() {
    let mut other = row("other_fn", 1);
    other.error_counts = [0; 4];
    let html = rendered(
        vec![
            key("f", 1, Kind::ErrorHandling),
            key("other_fn", 7, Kind::MagicNumber),
        ],
        vec![other],
    );
    assert!(html.contains("<td>magic: 42 (line 7)</td>"), "{html}");
}

/// Two functions on one line: each row shows its own findings only.
#[test]
fn a_finding_of_another_function_on_the_line_is_no_issue_of_the_row() {
    let html = rendered(
        vec![key("long_fn", 1, Kind::FunctionLength)],
        vec![row("long_fn", 1), row("short_fn", 1)],
    );
    assert!(html.contains("long_fn"), "{html}");
    assert!(!html.contains("short_fn"), "{html}");
}

/// A finding in another file, or of another function, says nothing about the row.
#[test]
fn a_finding_elsewhere_is_no_issue_of_the_row() {
    let mut elsewhere = row("elsewhere_fn", 5);
    elsewhere.file = "b.rs".into();
    elsewhere.place.file = "b.rs".into();
    let html = rendered(
        vec![key("elsewhere_fn", 5, Kind::Cognitive)],
        vec![elsewhere],
    );
    assert!(!html.contains("elsewhere_fn"), "{html}");
    let mut safe = row("safe_fn", 5);
    safe.unsafe_blocks = 0;
    let html = rendered(
        vec![
            key("safe_fn", 5, Kind::Cognitive),
            key("safe_fn", 9, Kind::Unsafe),
        ],
        vec![safe],
    );
    assert!(html.contains("safe_fn"), "{html}");
    assert!(!html.contains("unsafe"), "{html}");
}

/// Each count under its own name.
#[test]
fn the_error_counts_are_named() {
    let mut f = row("f", 1);
    f.error_counts = [1, 2, 3, 4];
    let html = rendered(vec![key("f", 1, Kind::ErrorHandling)], vec![f]);
    let names = "1unwrap, 2expect, 3panic/unreachable, 4todo/unimplemented";
    assert!(html.contains(names), "{html}");
}

/// The issue counts come from the record.
#[test]
fn a_row_carries_what_the_record_measured() {
    let record = crate::domain::analysis_data::FunctionRecord {
        complexity: Some(crate::domain::analysis_data::ComplexityMetricsRecord {
            cognitive_complexity: 11,
            cyclomatic_complexity: 12,
            max_nesting: 13,
            function_lines: 14,
            unsafe_blocks: 2,
            unwrap_count: 3,
            expect_count: 4,
            panic_count: 5,
            todo_count: 6,
            logic_count: 0,
            call_count: 0,
            hotspots: vec![],
            magic_numbers: vec![crate::domain::analysis_data::MagicNumberOccurrence {
                line: 7,
                value: "42".into(),
            }],
        }),
        ..crate::adapters::report::tests::fixtures::function_record(
            "a.rs",
            1,
            "f",
            crate::domain::analysis_data::FunctionClassification::Operation,
        )
    };
    let row = &build_complexity_data_view(&[record]).functions[0];
    assert_eq!(row.magic_numbers, [("42".to_string(), 7)]);
    assert_eq!((row.unsafe_blocks, row.error_counts), (2, [3, 4, 5, 6]));
    let columns = (
        row.cognitive,
        row.cyclomatic,
        row.max_nesting,
        row.function_lines,
    );
    assert_eq!(columns, (11, 12, 13, 14));
}
