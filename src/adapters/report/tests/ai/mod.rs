//! AI/TOON reporter tests, split into focused sub-files (each ≤ the SRP
//! file-length cap); shared imports + the build_ai_value/empty_analysis/
//! arch_common/make_reporter helpers live here and reach the sub-modules via
//! `use super::*`.

pub(super) use crate::config::Config;
pub(super) use crate::domain::analysis_data::FunctionRecord;
pub(super) use crate::domain::findings::{
    ArchitectureFinding, ComplexityFinding, ComplexityFindingKind, CouplingFinding,
    CouplingFindingDetails, CouplingFindingKind, DryFinding, DryFindingDetails, DryFindingKind,
    DuplicateParticipant, IospFinding, SrpFinding, SrpFindingDetails, SrpFindingKind, TqFinding,
    TqFindingKind,
};
pub(super) use crate::domain::Finding;
pub(super) use crate::ports::reporter::ReporterImpl;
pub(super) use crate::ports::Reporter;
pub(super) use crate::report::ai::{
    format_arch_entry, format_complexity_entry, format_coupling_entry, format_dry_entry,
    format_iosp_entry, format_srp_entry, format_tq_entry, AiOutputFormat, AiReporter,
};
pub(super) use crate::report::AnalysisResult;
pub(super) use serde_json::Value;

mod build_ai_value_shape;
mod details;
mod dimension_entries_a;
mod dimension_entries_b;
mod smoke_and_orphan;

/// Test-local helper: render via `AiReporter` with `Json` format and
/// parse back to `Value` so assertions can inspect structured data.
/// Lives here (not in production code) to keep the panic out of
/// production builds and avoid the architecture rule against loose
/// `#[cfg(test)]` items in production files.
pub(super) fn build_ai_value(analysis: &AnalysisResult, config: &Config) -> Value {
    let reporter = AiReporter {
        config,
        coverage_mode: analysis.summary.coverage_mode(),
        index_not_used: analysis.summary.index_not_used,
        summary: &analysis.summary,
        format: AiOutputFormat::Json,
    };
    let json_str = reporter.render(&analysis.findings, &analysis.data);
    serde_json::from_str(&json_str).expect("AiReporter::render(Json) must produce valid JSON")
}

pub(super) fn empty_analysis() -> AnalysisResult {
    AnalysisResult {
        results: vec![],
        summary: crate::report::Summary::default(),
        findings: crate::domain::AnalysisFindings::default(),
        data: crate::domain::AnalysisData::default(),
    }
}

pub(super) fn arch_common(file: &str, line: usize, severity: crate::domain::Severity) -> Finding {
    Finding {
        file: file.into(),
        line,
        column: None,
        rule_id: "architecture/test".into(),
        message: "test".into(),
        severity,
        suppressed: false,
    }
}

// ── AiReporter trait methods: per-dimension entry shape ────────────

/// A summary of nothing, for reporters built without an analysis.
fn no_summary() -> &'static crate::report::Summary {
    static NONE: std::sync::LazyLock<crate::report::Summary> =
        std::sync::LazyLock::new(crate::report::Summary::default);
    &NONE
}

pub(super) fn make_reporter(config: &Config) -> AiReporter<'_> {
    AiReporter {
        config,
        coverage_mode: "call-graph-only",
        index_not_used: false,
        summary: no_summary(),
        format: AiOutputFormat::Json,
    }
}

/// A visible, medium-severity `Finding` at `file:line` with message `x`.
pub(super) fn finding_at(
    _dimension: crate::findings::Dimension,
    rule_id: &str,
    file: &str,
    line: usize,
) -> Finding {
    Finding {
        file: file.into(),
        line,
        column: None,
        rule_id: rule_id.into(),
        message: "x".into(),
        severity: crate::domain::Severity::Medium,
        suppressed: false,
    }
}

/// Build one dimension's rows with a default-config reporter and format each
/// row into its AI entry.
pub(super) fn entries<R>(
    build: impl FnOnce(&AiReporter) -> Vec<R>,
    format: impl FnMut(R) -> Value,
) -> Vec<Value> {
    let config = Config::default();
    let rows = build(&make_reporter(&config));
    rows.into_iter().map(format).collect()
}

/// The `fn` field of the entry for an IOSP finding at `src/lib.rs:finding_line`,
/// with a single violation record (`MyType::bad_fn`) at `src/lib.rs:40`.
pub(super) fn resolved_iosp_fn(finding_line: usize) -> Value {
    let mut data = crate::domain::AnalysisData::default();
    data.functions.push(violation_record("src/lib.rs", 40));
    let f = IospFinding {
        function_at: crate::domain::FunctionPlace::default(),
        function: "Own::f".into(),
        ..iosp_finding("src/lib.rs", finding_line)
    };
    let entries = entries(|r| r.build_iosp(&[f]), format_iosp_entry);
    entries[0]["fn"].clone()
}

/// A Violation `FunctionRecord` for the IOSP function-name-resolution tests.
pub(super) fn violation_record(file: &str, line: usize) -> FunctionRecord {
    use crate::domain::analysis_data::FunctionClassification;
    FunctionRecord {
        has_receiver: false,
        name: "bad_fn".into(),
        file: file.into(),
        line,
        column: 0,
        qualified_name: "MyType::bad_fn".into(),
        parent_type: Some("MyType".into()),
        classification: FunctionClassification::Violation,
        severity: Some(crate::domain::Severity::Medium),
        complexity: None,
        limits: Default::default(),
        parameter_count: 0,
        own_calls: vec![],
        local_calls: vec![],
        enclosing: None,
        is_trait_impl: false,
        effort_score: None,
        iosp_suppressed: false,
    }
}

/// An IOSP violation `Finding` at `file:line` with no logic/call locations.
pub(super) fn iosp_finding(file: &str, line: usize) -> IospFinding {
    IospFinding {
        function_at: crate::domain::FunctionPlace::default(),
        function: String::new(),
        common: finding_at(
            crate::findings::Dimension::Iosp,
            "iosp/violation",
            file,
            line,
        ),
        logic_locations: vec![],
        call_locations: vec![],
        effort_score: None,
    }
}
