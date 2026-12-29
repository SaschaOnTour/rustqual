//! findings_list reporter tests.
//!
//! Tests construct typed findings directly (via AnalysisFindings) rather
//! than the legacy dimension-specific fields, since the migrated
//! `collect_all_findings` reads from the typed source.

use crate::domain::findings::{
    ArchitectureFinding, ComplexityFinding, ComplexityFindingKind, CouplingFinding,
    CouplingFindingDetails, CouplingFindingKind, DryFinding, DryFindingDetails, DryFindingKind,
    DuplicateParticipant, IospFinding, TqFinding, TqFindingKind,
};
use crate::domain::Finding;
use crate::report::findings_list::*;
use crate::report::{AnalysisResult, Summary};

fn empty_analysis() -> AnalysisResult {
    AnalysisResult {
        results: vec![],
        summary: Summary::default(),
        findings: crate::domain::AnalysisFindings::default(),
        data: crate::domain::AnalysisData::default(),
    }
}

fn common(file: &str, line: usize, _dim: crate::findings::Dimension) -> Finding {
    Finding {
        file: file.into(),
        line,
        column: None,
        rule_id: "test".into(),
        message: "test".into(),
        severity: crate::domain::Severity::Medium,
        suppressed: false,
    }
}

#[test]
fn test_collect_empty_analysis() {
    let analysis = empty_analysis();
    let findings = collect_all_findings(&analysis);
    assert!(findings.is_empty());
}

#[test]
fn test_collect_iosp_violation() {
    let mut analysis = empty_analysis();
    analysis.findings.iosp = vec![IospFinding {
        function_at: crate::domain::FunctionPlace::default(),
        function: String::new(),
        common: common("src/lib.rs", 5, crate::findings::Dimension::Iosp),
        logic_locations: vec![],
        call_locations: vec![],
        effort_score: None,
    }];
    let findings = collect_all_findings(&analysis);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].category, "VIOLATION");
}

#[test]
fn test_collect_magic_number_per_occurrence() {
    let mut analysis = empty_analysis();
    analysis.findings.complexity = vec![
        ComplexityFinding {
            function_at: crate::domain::FunctionPlace::default(),
            function: String::new(),
            common: common("src/lib.rs", 12, crate::findings::Dimension::Complexity),
            kind: ComplexityFindingKind::MagicNumber,
            metric_value: 1,
            threshold: 0,
        },
        ComplexityFinding {
            function_at: crate::domain::FunctionPlace::default(),
            function: String::new(),
            common: common("src/lib.rs", 15, crate::findings::Dimension::Complexity),
            kind: ComplexityFindingKind::MagicNumber,
            metric_value: 1,
            threshold: 0,
        },
    ];
    let findings = collect_all_findings(&analysis);
    assert_eq!(findings.len(), 2);
    assert_eq!(findings[0].category, "MAGIC_NUMBER");
    assert_eq!(findings[0].line, 12);
    assert_eq!(findings[1].line, 15);
}

#[test]
fn test_sorted_by_file_and_line() {
    let mut analysis = empty_analysis();
    analysis.findings.complexity = vec![
        ComplexityFinding {
            function_at: crate::domain::FunctionPlace::default(),
            function: String::new(),
            common: common("src/b.rs", 20, crate::findings::Dimension::Complexity),
            kind: ComplexityFindingKind::ErrorHandling,
            metric_value: 1,
            threshold: 0,
        },
        ComplexityFinding {
            function_at: crate::domain::FunctionPlace::default(),
            function: String::new(),
            common: common("src/a.rs", 10, crate::findings::Dimension::Complexity),
            kind: ComplexityFindingKind::ErrorHandling,
            metric_value: 1,
            threshold: 0,
        },
    ];
    let findings = collect_all_findings(&analysis);
    assert_eq!(findings[0].file, "src/a.rs");
    assert_eq!(findings[1].file, "src/b.rs");
}

#[test]
fn test_suppressed_not_collected() {
    let mut analysis = empty_analysis();
    let mut c = common("src/lib.rs", 5, crate::findings::Dimension::Iosp);
    c.suppressed = true;
    analysis.findings.iosp = vec![IospFinding {
        function_at: crate::domain::FunctionPlace::default(),
        function: String::new(),
        common: c,
        logic_locations: vec![],
        call_locations: vec![],
        effort_score: None,
    }];
    let findings = collect_all_findings(&analysis);
    assert!(findings.is_empty());
}

#[test]
fn test_total_findings_dry_duplicate_per_participant() {
    let mut analysis = empty_analysis();
    let participant = |name: &str, file: &str, line| DuplicateParticipant {
        function_at: crate::domain::FunctionPlace::new(file, line, 7),
        function_name: name.into(),
        file: file.into(),
        line,
        side: None,
    };
    let participants = vec![
        participant("fn_a", "src/a.rs", 10),
        participant("fn_b", "src/b.rs", 20),
    ];
    let finding = |(index, p): (usize, &DuplicateParticipant)| DryFinding {
        common: common(&p.file, p.line, crate::findings::Dimension::Dry),
        kind: DryFindingKind::DuplicateExact,
        details: DryFindingDetails::Duplicate {
            member: crate::domain::findings::GroupMember { id: 0, index },
            participants: participants.clone().into(),
            similarity: None,
        },
    };
    analysis.findings.dry = participants.iter().enumerate().map(finding).collect();
    let findings = collect_all_findings(&analysis);
    assert_eq!(findings.len(), 2);
    assert!(findings.iter().all(|f| f.category == "DUPLICATE"));
    let named: Vec<&str> = findings.iter().map(|f| f.function_name.as_str()).collect();
    assert_eq!(named, ["fn_a", "fn_b"]);
}

#[test]
fn test_total_findings_coupling_cycle_no_file() {
    let mut analysis = empty_analysis();
    let mut c = common("", 0, crate::findings::Dimension::Coupling);
    c.file = "".into();
    c.line = 0;
    analysis.findings.coupling = vec![CouplingFinding {
        common: c,
        kind: CouplingFindingKind::Cycle,
        details: CouplingFindingDetails::Cycle {
            modules: vec!["a".into(), "b".into(), "a".into()],
        },
    }];
    let findings = collect_all_findings(&analysis);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].category, "CYCLE");
    assert!(findings[0].file.is_empty());
}

#[test]
fn test_collect_architecture_finding() {
    let mut analysis = empty_analysis();
    analysis.findings.architecture = vec![ArchitectureFinding {
        common: common(
            "src/cli/handlers.rs",
            17,
            crate::findings::Dimension::Architecture,
        ),
    }];
    let findings = collect_all_findings(&analysis);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].category, "ARCHITECTURE");
    assert_eq!(findings[0].file, "src/cli/handlers.rs");
    assert_eq!(findings[0].line, 17);
}

#[test]
fn test_collect_test_quality_uncovered() {
    let mut analysis = empty_analysis();
    analysis.findings.test_quality = vec![TqFinding {
        common: common("src/lib.rs", 30, crate::findings::Dimension::TestQuality),
        kind: TqFindingKind::Uncovered,
        function_name: "uncovered_fn".into(),
        uncovered_lines: None,
        coverage: crate::adapters::report::test_support::evidence_for(
            crate::domain::findings::TqFindingKind::Uncovered,
        ),
    }];
    let findings = collect_all_findings(&analysis);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].category, "TQ_UNCOVERED");
}

#[test]
fn findings_list_includes_orphan_suppressions_via_snapshot_view() {
    use crate::domain::findings::OrphanSuppression;
    let mut analysis = empty_analysis();
    // Orphan suppressions now flow through `findings.orphan_suppressions`
    // (the trait-driven path) — the legacy `analysis.orphan_suppressions`
    // field is no longer the source for reporter rendering.
    analysis.findings.orphan_suppressions = vec![OrphanSuppression {
        marker: crate::domain::findings::MarkerKind::Allow,
        file: "src/foo.rs".into(),
        line: 42,
        dimensions: vec![crate::findings::Dimension::Srp],
        reason: Some("legacy marker".into()),
        target: None,
        kind: crate::domain::findings::OrphanKind::Stale,
    }];
    let findings = collect_all_findings(&analysis);
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].category, "ORPHAN_SUPPRESSION");
    assert!(findings[0].detail.contains("srp"));
    assert!(findings[0].detail.contains("legacy marker"));
}

#[test]
fn test_format_findings_empty_yields_empty_string() {
    let s = crate::report::findings_list::format_findings(&[]);
    assert!(
        s.is_empty(),
        "empty input must produce empty output; got `{s}`"
    );
}

#[test]
fn test_format_findings_emits_file_line_category_and_function_name() {
    let entries = vec![FindingEntry::new(
        ("src/foo.rs", 10, None),
        "VIOLATION",
        "logic + calls".into(),
        "fn_x".into(),
    )];
    let s = crate::report::findings_list::format_findings(&entries);
    assert!(
        s.contains("src/foo.rs:10"),
        "file:line preserved; got `{s}`"
    );
    assert!(s.contains("VIOLATION"), "category preserved; got `{s}`");
    assert!(s.contains("logic + calls"), "detail preserved; got `{s}`");
    assert!(s.contains("fn_x"), "function_name preserved; got `{s}`");
    assert!(s.contains("1 Finding"), "heading shows count; got `{s}`");
}

#[test]
fn api_marker_orphan_renders_as_qual_api_not_qual_allow() {
    // A stale `qual:api` carries no dimensions and no target, so the
    // qual:allow rendering would print a meaningless `qual:allow(<all>)` and
    // send the author looking for a suppression that isn't there.
    use crate::domain::findings::{MarkerKind, OrphanKind, OrphanSuppression};
    use crate::report::findings_list::orphan_to_finding_entry;
    let entry = orphan_to_finding_entry(&OrphanSuppression {
        marker: MarkerKind::Api,
        file: "src/lib.rs".into(),
        line: 1,
        dimensions: vec![],
        target: None,
        reason: Some("silences nothing".into()),
        kind: OrphanKind::Stale,
    });
    assert!(
        entry.detail.contains("qual:api"),
        "must name the actual marker: {}",
        entry.detail
    );
    assert!(
        !entry.detail.contains("qual:allow"),
        "must not claim it is a qual:allow: {}",
        entry.detail
    );
}

#[test]
fn an_entry_with_a_column_shows_it_after_the_line() {
    let at = |column| {
        FindingEntry::new(
            ("src/a.rs", 1, column),
            "VIOLATION",
            String::new(),
            "A::f".into(),
        )
    };
    let s = crate::report::findings_list::format_findings(&[at(Some(17)), at(Some(58)), at(None)]);
    assert!(s.contains("src/a.rs:1:17  VIOLATION"), "{s}");
    assert!(s.contains("src/a.rs:1:58  VIOLATION"), "{s}");
    assert!(s.contains("src/a.rs:1  VIOLATION"), "{s}");
}
