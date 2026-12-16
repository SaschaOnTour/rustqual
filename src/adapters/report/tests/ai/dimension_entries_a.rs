use super::*;
use crate::findings::Dimension;

#[test]
fn build_iosp_emits_violation_with_logic_and_call_lines() {
    use crate::domain::findings::{CallLocation, LogicLocation};
    let logic = |kind: &str, line| LogicLocation {
        kind: kind.into(),
        line,
    };
    let base = iosp_finding("src/lib.rs", 40);
    let f = IospFinding {
        common: Finding {
            message: "ignored".into(),
            ..base.common
        },
        logic_locations: vec![logic("if", 44), logic("for", 47)],
        call_locations: vec![CallLocation {
            name: "helper".into(),
            line: 50,
        }],
        effort_score: None,
    };
    let entries = entries(|r| r.build_iosp(&[f]), format_iosp_entry);
    assert_eq!(entries.len(), 1);
    let detail = entries[0]["detail"].as_str().unwrap();
    assert!(detail.contains("logic lines 44,47"), "got: {detail}");
    assert!(detail.contains("call lines 50"), "got: {detail}");
    assert_eq!(entries[0]["category"], "violation");
}

#[test]
fn build_iosp_resolves_function_name_via_data() {
    assert_eq!(resolved_iosp_fn(40), "MyType::bad_fn");
}

#[test]
fn report_complexity_threshold_findings_include_max() {
    let f = ComplexityFinding {
        common: finding_at(
            Dimension::Complexity,
            "complexity/cognitive",
            "src/lib.rs",
            1,
        ),
        kind: ComplexityFindingKind::Cognitive,
        metric_value: 25,
        threshold: 10,
        hotspot: None,
    };
    let entries = entries(|r| r.build_complexity(&[f]), format_complexity_entry);
    assert_eq!(entries[0]["category"], "cognitive_complexity");
    let detail = entries[0]["detail"].as_str().unwrap();
    assert!(detail.contains("25"), "got: {detail}");
    assert!(detail.contains("max 10"), "got: {detail}");
}

#[test]
fn report_dry_duplicate_includes_partner_locations() {
    let participant = |name: &str, file: &str, line| DuplicateParticipant {
        function_name: name.into(),
        file: file.into(),
        line,
        side: None,
    };
    let f = DryFinding {
        common: finding_at(Dimension::Dry, "dry/duplicate/exact", "src/a.rs", 10),
        kind: DryFindingKind::DuplicateExact,
        details: DryFindingDetails::Duplicate {
            participants: vec![
                participant("fn_a", "src/a.rs", 10),
                participant("fn_b", "src/b.rs", 20),
            ]
            .into(),
            similarity: None,
        },
    };
    let entries = entries(|r| r.build_dry(&[f]), format_dry_entry);
    assert_eq!(entries[0]["category"], "duplicate");
    let detail = entries[0]["detail"].as_str().unwrap();
    assert!(detail.contains("src/b.rs:20"), "got: {detail}");
    assert!(
        !detail.contains("src/a.rs:10"),
        "self-link excluded; got: {detail}"
    );
}

#[test]
fn report_dry_dead_code_uses_suggestion() {
    let f = DryFinding {
        common: finding_at(Dimension::Dry, "dry/dead_code/uncalled", "src/foo.rs", 5),
        kind: DryFindingKind::DeadCodeUncalled,
        details: DryFindingDetails::DeadCode {
            qualified_name: "module::dead_fn".into(),
            suggestion: Some("remove".into()),
        },
    };
    let entries = entries(|r| r.build_dry(&[f]), format_dry_entry);
    let detail = entries[0]["detail"].as_str().unwrap();
    assert!(detail.contains("module::dead_fn"));
    assert!(detail.contains("remove"));
}
