//! Which function a findings-list entry names: the one its finding names.
//! The analysis decides that by where the function's name stands; the list
//! looks nothing up, so a function at the finding's line changes nothing.
use crate::domain::findings::{
    ComplexityFinding, ComplexityFindingKind, DryFinding, DryFindingDetails, DryFindingKind,
    SrpFinding, SrpFindingDetails, SrpFindingKind,
};
use crate::domain::{AnalysisData, AnalysisFindings, Dimension, Finding, FunctionPlace, Severity};
use crate::report::findings_list::{collect_all_findings, FindingEntry};
use crate::report::{AnalysisResult, Summary};

fn common(_dim: Dimension) -> Finding {
    Finding {
        file: "lib.rs".into(),
        line: 3,
        column: None,
        rule_id: "r".into(),
        message: "m".into(),
        severity: Severity::Medium,
        suppressed: false,
    }
}

/// The entries of `findings`, with a function `other_fn` at their line.
fn entries(findings: AnalysisFindings) -> Vec<FindingEntry> {
    let other = super::fixtures::function_record(
        "lib.rs",
        3,
        "other_fn",
        crate::domain::analysis_data::FunctionClassification::Operation,
    );
    collect_all_findings(&AnalysisResult {
        results: vec![],
        summary: Summary::default(),
        findings,
        data: AnalysisData {
            functions: vec![other],
            ..Default::default()
        },
    })
}

fn srp_entry(f: SrpFinding) -> FindingEntry {
    let findings = AnalysisFindings {
        srp: vec![f],
        ..Default::default()
    };
    entries(findings).remove(0)
}

fn dry_entry(f: DryFinding) -> FindingEntry {
    let findings = AnalysisFindings {
        dry: vec![f],
        ..Default::default()
    };
    entries(findings).remove(0)
}

/// A complexity finding names its own function, whatever stands at its line.
#[test]
fn a_complexity_finding_names_its_own_function() {
    let f = ComplexityFinding {
        function_at: FunctionPlace::new("lib.rs", 3, 7),
        function: "own_fn".into(),
        common: common(Dimension::Complexity),
        kind: ComplexityFindingKind::Cognitive,
        metric_value: 10,
        threshold: 0,
    };
    let findings = AnalysisFindings {
        complexity: vec![f],
        ..Default::default()
    };
    assert_eq!(entries(findings)[0].function_name, "own_fn");
}

/// A finding about a struct names no function, also where one shares its line.
#[test]
fn a_struct_finding_names_no_function() {
    let f = SrpFinding {
        function: None,
        common: common(Dimension::Srp),
        kind: SrpFindingKind::StructCohesion,
        details: SrpFindingDetails::StructCohesion {
            struct_name: "S".into(),
            lcom4: 1,
            field_count: 0,
            method_count: 0,
            fan_out: 0,
            composite_score: 0.0,
            clusters: vec![],
        },
    };
    assert_eq!(srp_entry(f).function_name, "");
}

/// A structural finding about a method names it; one about a type or a
/// trait names none.
#[test]
fn a_structural_finding_names_its_method() {
    let structural = |function: Option<&str>| SrpFinding {
        function: function.map(str::to_string),
        common: common(Dimension::Srp),
        kind: SrpFindingKind::Structural,
        details: SrpFindingDetails::Structural {
            item_name: "z".into(),
            code: "SLM".into(),
            detail: String::new(),
        },
    };
    assert_eq!(srp_entry(structural(Some("A::z"))).function_name, "A::z");
    assert_eq!(srp_entry(structural(None)).function_name, "");
}

/// A dead function names itself as the analysis names it.
#[test]
fn a_dead_function_names_itself() {
    let f = DryFinding {
        common: common(Dimension::Dry),
        kind: DryFindingKind::DeadCodeUncalled,
        details: DryFindingDetails::DeadCode {
            qualified_name: "Foo<T>::alpha".into(),
            suggestion: None,
            hint: "",
        },
    };
    assert_eq!(dry_entry(f).function_name, "Foo<T>::alpha");
}

/// A fragment inside a body is named after the function it stands in, not
/// after the function whose name stands at its line.
#[test]
fn a_fragment_inside_a_body_is_named_by_its_participant() {
    let fn_a = FunctionPlace::new("lib.rs", 1, 3);
    let f = DryFinding {
        common: common(Dimension::Dry),
        kind: DryFindingKind::Fragment,
        details: DryFindingDetails::Fragment {
            member: crate::domain::findings::GroupMember { id: 0, index: 0 },
            participants: vec![crate::domain::findings::FragmentParticipant {
                function_at: fn_a,
                function_name: "fn_a".into(),
                file: "lib.rs".into(),
                line: 3,
                column: 0,
                end_line: 5,
                used_markers: vec![],
            }]
            .into(),
            statement_count: 3,
        },
    };
    assert_eq!(dry_entry(f).function_name, "fn_a");
}

/// A dead type, constant or field is no function's: it names none, also
/// where a function stands at its line.
#[test]
fn a_dead_declaration_names_no_function() {
    let f = DryFinding {
        common: common(Dimension::Dry),
        kind: DryFindingKind::DeadTypeUnused,
        details: DryFindingDetails::DeadType {
            name: "B".into(),
            item: "struct",
            suggestion: String::new(),
            hint: "",
        },
    };
    assert_eq!(dry_entry(f).function_name, "");
}
