use crate::adapters::analyzers::iosp::{
    CallOccurrence, Classification, ComplexityMetrics, FunctionAnalysis, LogicOccurrence,
    MagicNumberOccurrence,
};
use crate::adapters::report::test_support::make_result;
use crate::ports::Reporter;
use crate::report::html::*;
use crate::report::Summary;

/// Test-local helper: instantiate the reporter and render. Replaces
/// the production `build_html_string` shim (whose only consumer was
/// these tests).
fn build_html_string(analysis: &AnalysisResult) -> String {
    HtmlReporter {
        summary: &analysis.summary,
    }
    .render(&analysis.findings, &analysis.data)
}

fn make_analysis(results: Vec<FunctionAnalysis>) -> AnalysisResult {
    let mut summary = Summary::from_results(&results);
    summary.compute_quality_score(&crate::config::sections::DEFAULT_QUALITY_WEIGHTS);
    let config = crate::config::Config::default();
    let data = crate::app::projection::project_data(
        &results,
        None,
        None,
        &crate::config::Config::default(),
    );
    let findings = crate::domain::AnalysisFindings {
        iosp: crate::app::projection::project_iosp(&results),
        complexity: crate::app::projection::project_complexity(&results, &config),
        ..Default::default()
    };
    AnalysisResult {
        results,
        summary,
        findings,
        data,
    }
}

#[test]
fn test_html_contains_doctype() {
    let analysis = make_analysis(vec![make_result("f", Classification::Operation)]);
    let html = build_html_string(&analysis);
    assert!(html.starts_with("<!DOCTYPE html>"));
}

#[test]
fn test_html_contains_style() {
    let analysis = make_analysis(vec![make_result("f", Classification::Operation)]);
    let html = build_html_string(&analysis);
    assert!(html.contains("<style>"));
    assert!(html.contains("</style>"));
}

#[test]
fn test_html_contains_dashboard() {
    let analysis = make_analysis(vec![make_result("f", Classification::Operation)]);
    let html = build_html_string(&analysis);
    assert!(html.contains("class=\"dashboard\""));
    assert!(html.contains("Quality Score:"));
}

#[test]
fn test_html_quality_score_displayed() {
    let analysis = make_analysis(vec![make_result("f", Classification::Operation)]);
    let html = build_html_string(&analysis);
    assert!(html.contains("100.0%"));
}

#[test]
fn test_html_iosp_section_present() {
    let analysis = make_analysis(vec![make_result("f", Classification::Operation)]);
    let html = build_html_string(&analysis);
    assert!(html.contains("IOSP"));
    assert!(html.contains("No IOSP violations."));
}

#[test]
fn test_html_no_violations_message() {
    let analysis = make_analysis(vec![make_result("f", Classification::Integration)]);
    let html = build_html_string(&analysis);
    assert!(html.contains("No IOSP violations."));
}

#[test]
fn test_html_with_violations_table() {
    let analysis = make_analysis(vec![make_result(
        "bad_fn",
        Classification::Violation {
            logic_locations: vec![LogicOccurrence {
                kind: "if".into(),
                line: 5,
            }],
            call_locations: vec![CallOccurrence {
                name: "helper".into(),
                line: 6,
                local: None,
            }],
        },
    )]);
    let html = build_html_string(&analysis);
    assert!(html.contains("bad_fn"));
    assert!(html.contains("<table>"));
    assert!(html.contains("helper"));
}

/// A function reported for its `unsafe` alone is listed, with what is reported.
#[test]
fn a_function_with_only_unsafe_is_listed() {
    let mut func = make_result("raw_fn", Classification::Operation);
    func.complexity = Some(ComplexityMetrics {
        unsafe_blocks: 2,
        ..Default::default()
    });
    func.unsafe_warning = true;
    let html = build_html_string(&make_analysis(vec![func]));
    assert!(html.contains("raw_fn"), "{html}");
    assert!(html.contains("2 unsafe"), "{html}");
}

#[test]
fn test_html_complexity_section() {
    let mut func = make_result("complex_fn", Classification::Operation);
    func.complexity = Some(ComplexityMetrics {
        logic_count: 5,
        call_count: 0,
        max_nesting: 3,
        cognitive_complexity: 20,
        cyclomatic_complexity: 12,
        magic_numbers: vec![MagicNumberOccurrence {
            line: 10,
            value: "42".to_string(),
        }],
        ..Default::default()
    });
    func.cognitive_warning = true;
    func.magic_number_warning = true;
    let analysis = make_analysis(vec![func]);
    let html = build_html_string(&analysis);
    assert!(html.contains("complex_fn"));
    assert!(html.contains("magic: 42 (line 10)"), "{html}");
}

#[test]
fn test_html_dry_section_empty() {
    let analysis = make_analysis(vec![make_result("f", Classification::Operation)]);
    let html = build_html_string(&analysis);
    assert!(html.contains("No DRY issues found."));
}

#[test]
fn test_html_srp_section_empty() {
    let analysis = make_analysis(vec![make_result("f", Classification::Operation)]);
    let html = build_html_string(&analysis);
    assert!(html.contains("No SRP warnings."));
}

#[test]
fn test_html_coupling_section_empty() {
    let analysis = make_analysis(vec![make_result("f", Classification::Operation)]);
    let html = build_html_string(&analysis);
    assert!(html.contains("No coupling data."));
}

#[test]
fn test_html_self_contained_no_external() {
    let analysis = make_analysis(vec![make_result("f", Classification::Operation)]);
    let html = build_html_string(&analysis);
    // No external resource references
    assert!(!html.contains("http://"));
    assert!(!html.contains("https://"));
    assert!(!html.contains("<link"));
    assert!(!html.contains("<script src"));
}

#[test]
fn test_html_empty_results() {
    let analysis = make_analysis(vec![]);
    let html = build_html_string(&analysis);
    assert!(html.contains("<!DOCTYPE html>"));
    assert!(html.contains("</html>"));
}

#[test]
fn test_html_footer_closes_tags() {
    let analysis = make_analysis(vec![make_result("f", Classification::Operation)]);
    let html = build_html_string(&analysis);
    assert!(html.contains("</body>"));
    assert!(html.contains("</html>"));
    assert!(html.contains("rustqual"));
}

#[test]
fn test_html_escapes_special_chars() {
    let escaped = html_escape("<script>alert('xss')</script>");
    assert!(escaped.contains("&lt;"));
    assert!(escaped.contains("&gt;"));
    assert!(!escaped.contains("<script>"));
}

#[test]
fn test_html_renders_architecture_findings() {
    let mut analysis = make_analysis(vec![]);
    analysis.findings.architecture = vec![crate::domain::findings::ArchitectureFinding {
        common: crate::domain::Finding {
            file: "src/cli/handlers.rs".into(),
            line: 17,
            column: None,
            rule_id: "architecture/call_parity/no_delegation".into(),
            message: "cli pub fn delegates to no application function".into(),
            severity: crate::domain::Severity::Medium,
            suppressed: false,
        },
    }];
    let html = build_html_string(&analysis);
    assert!(
        html.contains("architecture/call_parity/no_delegation"),
        "HTML must contain the architecture rule_id; got:\n{html}"
    );
    assert!(
        html.contains("src/cli/handlers.rs"),
        "HTML must contain the architecture finding file path"
    );
}

#[test]
fn html_reporter_renders_orphans_via_snapshot_view() {
    // Construct the reporter with NO orphan_suppressions struct-field
    // bypass and populate `findings.orphan_suppressions`. Output must
    // include the orphan section — proving render flows through
    // `build_orphans` → `Snapshot::orphans` → `publish`.
    use crate::domain::findings::OrphanSuppression;
    let mut analysis = make_analysis(vec![]);
    analysis.findings.orphan_suppressions = vec![OrphanSuppression {
        marker: crate::domain::findings::MarkerKind::Allow,
        file: "src/foo.rs".into(),
        line: 42,
        dimensions: vec![crate::findings::Dimension::Iosp],
        reason: Some("legacy".into()),
        target: None,
        kind: crate::domain::findings::OrphanKind::Stale,
    }];
    // Reporter struct WITHOUT the orphan_suppressions field — the
    // bypass path is gone; only the trait-driven snapshot view is left.
    let html = HtmlReporter {
        summary: &analysis.summary,
    }
    .render(&analysis.findings, &analysis.data);
    assert!(
        html.contains("src/foo.rs"),
        "HTML must include orphan file path from snapshot.orphans, got:\n{html}"
    );
    assert!(
        html.contains("Orphan") || html.contains("ORPHAN"),
        "HTML must include orphan section heading from snapshot.orphans, got:\n{html}"
    );
    assert!(
        html.contains("<th>Status</th>") && html.contains("<td>stale</td>"),
        "HTML orphan table must carry a Status column, got:\n{html}"
    );
}
