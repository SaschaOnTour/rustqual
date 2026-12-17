//! `run_analysis` / `analyze_and_output` / `output_results`: the pipeline
//! populates each dimension's part of the `AnalysisResult`.

use super::*;
use crate::adapters::analyzers::iosp::Classification;
use crate::app::pipeline::{analyze_and_output, output_results, run_analysis};
use crate::config::Config;
use crate::report::AnalysisResult;
use std::fs;

#[test]
fn test_run_analysis_empty_input() {
    let parsed: Vec<(String, String, syn::File)> = vec![];
    let config = Config::default();
    let analysis = run_analysis(parsed, &config);
    assert!(analysis.results.is_empty());
    assert_eq!(analysis.summary.total, 0);
}

#[test]
fn test_run_analysis_trivial_function() {
    let source = "fn empty() {}";
    let analysis = analysed_as("test.rs", source);
    assert_eq!(analysis.results.len(), 1);
    assert!(matches!(
        analysis.results[0].classification,
        Classification::Trivial
    ));
    assert_eq!(analysis.summary.trivial, 1);
}

#[test]
fn test_output_results_dispatches_text_format_on_empty_analysis() {
    // Pipeline dispatch test: `output_results` is a thin dispatcher
    // over OutputFormat. The data-transformation paths (per-reporter)
    // have their own value-asserting tests; here we only verify the
    // dispatch wires up without panicking and that the Text branch is
    // reachable for an empty analysis. (Output capture would require
    // redirecting stdout, which adds complexity without catching any
    // additional class of regression — every reporter has its own
    // value-asserting tests now.)
    let results = vec![];
    let summary = crate::report::Summary::from_results(&results);
    let analysis = AnalysisResult {
        results,
        summary,
        findings: crate::domain::AnalysisFindings::default(),
        data: crate::domain::AnalysisData::default(),
    };
    output_results(
        &analysis,
        &crate::OutputFormat::Text,
        false,
        false,
        &crate::config::Config::default(),
    );
}

// ── Pipeline integration: Analyzer → AnalysisResult per dimension (v1.2.1) ──
//
// Lock-in test for run_analysis: when the input contains code that triggers
// each dimension, the corresponding AnalysisResult fields must be populated.
// Today this passes — purpose is to catch silent regressions during the
// per-dimension Finding-typing refactor (typed AnalysisFindings).

#[test]
fn test_run_analysis_populates_iosp_dimension() {
    // IOSP violation: mutual recursion ensures neither function gets safe-
    // target-reclassified back to Operation (each is the other's
    // Violation-target). Pattern matches existing iosp/tests/root.rs:test_violation_mixed.
    let code = r#"
fn helper(x: i32) { if x > 0 { violator(x); } }
fn violator(x: i32) {
    let _y = x;
    if _y > 0 {
        helper(_y);
    }
}
"#;
    let analysis = analysed_as("test.rs", code);
    assert!(
        analysis
            .results
            .iter()
            .any(|f| matches!(f.classification, Classification::Violation { .. })),
        "IOSP violation not found: {:?}",
        analysis
            .results
            .iter()
            .map(|f| (&f.name, &f.classification))
            .collect::<Vec<_>>()
    );
    assert!(analysis.summary.violations >= 1, "summary.violations == 0");
    // Typed projection: findings.iosp must mirror IOSP violations.
    assert!(
        !analysis.findings.iosp.is_empty(),
        "findings.iosp empty despite IOSP violations present"
    );
    assert!(
        analysis
            .findings
            .iosp
            .iter()
            .any(|f| f.common.rule_id == "iosp/violation"),
        "expected iosp/violation rule_id on findings.iosp"
    );
}

#[test]
fn test_run_analysis_populates_dry_duplicates() {
    // Two identical non-trivial functions should be flagged as duplicates.
    // Body is large enough to clear the default min_tokens / min_lines /
    // min_statements thresholds.
    let source = r#"
fn alpha(x: i32, y: i32) -> i32 {
    let a = x + y + 1;
    let b = a * 2;
    let c = b - 3;
    let d = c + a;
    let e = d * b;
    e + a + b + c
}
fn beta(x: i32, y: i32) -> i32 {
    let a = x + y + 1;
    let b = a * 2;
    let c = b - 3;
    let d = c + a;
    let e = d * b;
    e + a + b + c
}
"#;
    let analysis = analysed_as("test.rs", source);
    assert!(
        !analysis.findings.dry.is_empty(),
        "findings.dry empty — duplicate not detected"
    );
    assert!(
        analysis
            .findings
            .dry
            .iter()
            .any(|f| f.common.rule_id == "dry/duplicate/exact"),
        "expected dry/duplicate/exact rule_id on findings.dry; got {:?}",
        analysis
            .findings
            .dry
            .iter()
            .map(|f| f.common.rule_id.as_str())
            .collect::<Vec<_>>()
    );
}

#[test]
fn test_run_analysis_populates_complexity_metrics() {
    // Function with measurable complexity must have complexity metrics filled.
    let source = r#"
fn measured(x: i32) -> i32 {
    if x > 0 {
        if x > 10 {
            return x * 2;
        }
        return x + 1;
    }
    -x
}
"#;
    let analysis = analysed_as("test.rs", source);
    let measured = analysis
        .results
        .iter()
        .find(|f| f.name == "measured")
        .expect("measured function missing from results");
    assert!(
        measured.complexity.is_some(),
        "complexity metrics missing for non-trivial function"
    );
    let m = measured.complexity.as_ref().unwrap();
    assert!(
        m.cyclomatic_complexity > 1,
        "cyclomatic_complexity should reflect branching"
    );
}

#[test]
fn test_run_analysis_findings_architecture_field_present() {
    // Architecture is configured off by default; the typed
    // `findings.architecture` field must exist and be empty.
    let parsed: Vec<(String, String, syn::File)> = vec![];
    let config = Config::default();
    let analysis = run_analysis(parsed, &config);
    assert!(analysis.findings.architecture.is_empty());
    let _len: usize = analysis.findings.architecture.len();
}

#[test]
fn test_analyze_and_output_returns_analyzed_functions() {
    // `analyze_and_output` orchestrates collect → parse → analyze → print and
    // returns the `AnalysisResult` it printed. Asserting the returned analysis
    // contains the fixture's functions pins the orchestration against being
    // replaced by a no-op (the four delegated calls being skipped).
    let tmp = test_dir();
    fs::write(
        tmp.path().join("lib.rs"),
        "fn alpha() {}\nfn beta() { alpha(); }\n",
    )
    .unwrap();
    let mut config = Config::default();
    config.compile();
    let analysis = analyze_and_output(
        tmp.path(),
        &config,
        &crate::cli::OutputFormat::Text,
        false,
        false,
    );
    assert!(
        analysis.results.iter().any(|f| f.name == "alpha"),
        "returned analysis must carry the fixture's functions, got {:?}",
        analysis.results.iter().map(|f| &f.name).collect::<Vec<_>>()
    );
}
