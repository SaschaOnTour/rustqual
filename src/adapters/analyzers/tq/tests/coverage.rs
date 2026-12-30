use crate::adapters::analyzers::iosp::{
    test_support::make_result, Ask, Classification, ComplexityMetrics, EvaluatedLogic,
    FunctionAnalysis,
};
use crate::adapters::analyzers::tq::coverage;
use crate::adapters::analyzers::tq::executions::runs_by_place;
use crate::adapters::analyzers::tq::llvm_json::FileCoverage;
use crate::adapters::analyzers::tq::{TqWarning, TqWarningKind};
use std::collections::HashMap;

/// TQ-004 over `report`, its runs placed as the analysis places them.
fn detect_uncovered_functions(
    results: &[FunctionAnalysis],
    report: &HashMap<String, FileCoverage>,
) -> Vec<TqWarning> {
    coverage::detect_uncovered_functions(results, &runs_by_place(results, report))
}

/// TQ-005 over `report`, its runs placed as the analysis places them.
pub(super) fn detect_untested_logic(
    results: &[FunctionAnalysis],
    report: &HashMap<String, FileCoverage>,
) -> Vec<TqWarning> {
    coverage::detect_untested_logic(results, report, &runs_by_place(results, report))
}

/// `name` in `file`, its header on `line` up to its `{`.
fn make_func(name: &str, file: &str, line: usize) -> FunctionAnalysis {
    FunctionAnalysis {
        file: file.to_string(),
        line,
        header: (line, 0),
        body: (line, 20),
        ..make_result(name, Classification::Operation)
    }
}

/// A report's data of a file: a run at the start of each line `runs`
/// names, as `make_func` places a function there.
fn file_data(runs: &[(usize, u64)], line_hits: &[(usize, u64)]) -> FileCoverage {
    FileCoverage {
        functions: runs
            .iter()
            .map(|(line, c)| ((*line, 1), Some(*c)))
            .collect(),
        line_hits: line_hits.iter().copied().collect(),
        places: Vec::new(),
    }
}

/// A report of `src/lib.rs` alone.
pub(super) fn lib_report(
    runs: &[(usize, u64)],
    line_hits: &[(usize, u64)],
) -> HashMap<String, FileCoverage> {
    HashMap::from([("src/lib.rs".to_string(), file_data(runs, line_hits))])
}

/// A function at `src/lib.rs:10` with the given `(kind, line)` logic.
pub(super) fn func_with_logic(name: &str, logic: &[(&str, usize)]) -> FunctionAnalysis {
    let mut func = make_func(name, "src/lib.rs", 10);
    func.complexity = Some(ComplexityMetrics {
        logic_occurrences: logic
            .iter()
            .map(|(kind, line)| EvaluatedLogic {
                kind: kind.to_string(),
                line: *line,
                asks: vec![Ask::At((*line, 0))],
            })
            .collect(),
        ..Default::default()
    });
    func
}

/// TQ-004 warnings for `func` when the report records zero hits for it.
fn uncovered_at_zero_hits(func: FunctionAnalysis) -> Vec<TqWarning> {
    let report = lib_report(&[(func.line, 0)], &[]);
    detect_uncovered_functions(&[func], &report)
}

/// TQ-005 warnings for `func` under a report with the given line hits, in
/// which `func` ran: TQ-005 judges only a function the report has a run of.
fn untested_logic_of(func: FunctionAnalysis, line_hits: &[(usize, u64)]) -> Vec<TqWarning> {
    let report = lib_report(&[(func.line, 1)], line_hits);
    detect_untested_logic(&[func], &report)
}

// ── TQ-004 tests ────────────────────────────────────────

#[test]
fn uncovered_function_is_flagged_regardless_of_name() {
    // A function with zero hits is flagged Uncovered. The second case guards a
    // real regression: a production function merely *named* `test_*` (no test
    // attribute, is_test = false) is real production code and must still be
    // coverage-checked — the old name-prefix heuristic wrongly skipped it.
    for (label, fn_name) in [
        ("ordinary production fn", "process"),
        ("production fn named like a test", "test_connection"),
    ] {
        let results = vec![make_func(fn_name, "src/lib.rs", 10)];
        let report = lib_report(&[(10, 0)], &[]);
        let warnings = detect_uncovered_functions(&results, &report);
        assert_eq!(warnings.len(), 1, "case {label}");
        assert_eq!(warnings[0].kind, TqWarningKind::Uncovered, "case {label}");
    }
}

#[test]
fn test_covered_function_no_warning() {
    let results = vec![make_func("process", "src/lib.rs", 10)];
    let report = lib_report(&[(10, 5)], &[]);
    let warnings = detect_uncovered_functions(&results, &report);
    assert!(warnings.is_empty());
}

#[test]
fn test_function_not_in_the_report_no_warning() {
    let results = vec![make_func("process", "src/lib.rs", 10)];
    let report = HashMap::new();
    let warnings = detect_uncovered_functions(&results, &report);
    assert!(warnings.is_empty());
}

#[test]
fn cfg_excluded_fn_present_in_results_but_absent_from_the_report_not_flagged() {
    // Repro for the wasm-only / cfg-gated coverage discrepancy: rustqual parses
    // source cfg-agnostically (so `excluded_fn` IS in `all_results`), but the
    // coverage run built a target where it was cfg'd out — so the file IS in the
    // report (its sibling `native_fn` was covered) while `excluded_fn` appears in
    // NEITHER its functions NOR its line hits. It must NOT be reported as Uncovered
    // (TQ-004) or UntestedLogic (TQ-005): "not built in this target" ≠ "0 hits".
    let native = make_func("native_fn", "src/lib.rs", 5);
    let mut excluded = make_func("excluded_fn", "src/lib.rs", 12);
    excluded.complexity = Some(ComplexityMetrics {
        logic_occurrences: vec![EvaluatedLogic {
            kind: "if".to_string(),
            line: 13,
            asks: vec![Ask::At((13, 4))],
        }],
        ..Default::default()
    });
    let results = vec![native, excluded];
    // Only native_fn is in the coverage artifact (hit + its line); excluded_fn
    // and its lines are entirely absent, exactly as llvm-cov emits when the
    // function is cfg'd out of the built target.
    let report = lib_report(&[(5, 3)], &[(5, 3)]);
    let uncovered = detect_uncovered_functions(&results, &report);
    assert!(
        !uncovered.iter().any(|w| w.function_name == "excluded_fn"),
        "cfg-excluded fn absent from the report must not be Uncovered, got {uncovered:?}"
    );
    let untested_logic = detect_untested_logic(&results, &report);
    assert!(
        !untested_logic
            .iter()
            .any(|w| w.function_name == "excluded_fn"),
        "cfg-excluded fn's logic lines absent from the report must not be UntestedLogic, got {untested_logic:?}"
    );
}

#[test]
fn test_function_excluded_by_is_test_flag() {
    // Test entry points are excluded via the analyzer-computed `is_test`
    // flag (attribute/cfg/path aware), not by a `test_` name prefix —
    // so a `#[tokio::test]`-style fn with any name is excluded.
    let mut func = make_func("five_oh_two_twice", "src/lib.rs", 10);
    func.is_test = true;
    assert!(uncovered_at_zero_hits(func).is_empty());
}

#[test]
fn a_marker_for_iosp_leaves_the_coverage_checks_alone() {
    // `qual:allow(iosp)` excuses mixing logic and calls, not a function no
    // test runs: each coverage check has its own marker.
    let mut func = make_func("process", "src/lib.rs", 10);
    func.iosp_suppressed = true;
    assert_eq!(uncovered_at_zero_hits(func).len(), 1);
    let mut func = func_with_logic("process", &[("if", 15)]);
    func.iosp_suppressed = true;
    assert_eq!(untested_logic_of(func, &[(15, 0)]).len(), 1);
}

// ── TQ-005 tests ────────────────────────────────────────

#[test]
fn untested_logic_in_test_function_excluded() {
    // TQ-005 must also key off the `is_test` flag: uncovered logic in a
    // test function is not a coverage gap to report.
    let mut func = func_with_logic("verifies_retry", &[("if", 15)]);
    func.is_test = true;
    let warnings = untested_logic_of(func, &[(15, 0)]);
    assert!(
        warnings.is_empty(),
        "uncovered logic in a test function must not be flagged: {warnings:?}"
    );
}

#[test]
fn test_untested_logic_detected() {
    let func = func_with_logic("process", &[("if", 15)]);
    let warnings = untested_logic_of(func, &[(15, 0)]);
    assert_eq!(warnings.len(), 1);
    match &warnings[0].kind {
        TqWarningKind::UntestedLogic { uncovered_lines } => {
            assert_eq!(uncovered_lines.len(), 1);
            assert_eq!(uncovered_lines[0], ("if".to_string(), 15));
        }
        _ => panic!("expected UntestedLogic"),
    }
}

#[test]
fn test_covered_logic_no_warning() {
    let func = func_with_logic("process", &[("if", 15)]);
    let warnings = untested_logic_of(func, &[(15, 3)]);
    assert!(warnings.is_empty());
}

/// A line another function shares says nothing of one the report has no
/// run of: compiled out of the test build, it never ran nor was measured
/// (#89 R8-12).
#[test]
fn logic_of_a_function_without_a_run_is_not_judged() {
    let func = func_with_logic("process", &[("if", 15)]);
    let warnings = detect_untested_logic(&[func], &lib_report(&[], &[(15, 0)]));
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn test_logic_line_not_in_the_report_no_warning() {
    let results = vec![func_with_logic("process", &[("if", 15)])];
    let report = HashMap::new(); // no coverage data at all
    let warnings = detect_untested_logic(&results, &report);
    assert!(warnings.is_empty());
}

#[test]
fn test_no_logic_no_warning() {
    let func = make_func("process", "src/lib.rs", 10);
    let results = vec![func];
    let report = lib_report(&[], &[(15, 0)]);
    let warnings = detect_untested_logic(&results, &report);
    assert!(warnings.is_empty());
}

#[test]
fn test_multiple_uncovered_logic_lines_one_warning() {
    let func = func_with_logic("process", &[("if", 15), ("match", 20)]);
    let warnings = untested_logic_of(func, &[(15, 0), (20, 0)]);
    assert_eq!(
        warnings.len(),
        1,
        "one warning per function, not per logic line"
    );
    match &warnings[0].kind {
        TqWarningKind::UntestedLogic { uncovered_lines } => {
            assert_eq!(uncovered_lines.len(), 2);
        }
        _ => panic!("expected UntestedLogic"),
    }
}
