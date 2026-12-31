//! The findings-list entry of a coupling limit breach.
use crate::domain::findings::{
    CouplingBreach, CouplingFinding, CouplingFindingDetails, CouplingFindingKind, CouplingLimit,
};
use crate::domain::{AnalysisData, AnalysisFindings, Finding, Severity};
use crate::report::findings_list::collect_all_findings;
use crate::report::{AnalysisResult, Summary};

#[test]
fn a_coupling_breach_names_module_and_limit() {
    let breach = CouplingBreach {
        limit: CouplingLimit::FanIn,
        value: 7.0,
        max: 5.0,
    };
    let f = CouplingFinding {
        common: Finding {
            file: String::new(),
            line: 0,
            column: None,
            rule_id: "coupling/threshold".into(),
            message: String::new(),
            severity: Severity::Medium,
            suppressed: false,
        },
        kind: CouplingFindingKind::ThresholdExceeded,
        details: CouplingFindingDetails::ThresholdExceeded {
            module_name: "m".into(),
            breach,
        },
    };
    let entry = collect_all_findings(&AnalysisResult {
        results: vec![],
        summary: Summary::default(),
        findings: AnalysisFindings {
            coupling: vec![f],
            ..Default::default()
        },
        data: AnalysisData::default(),
    })
    .into_iter()
    .next()
    .expect("one entry");
    assert_eq!(
        (entry.category, entry.detail.as_str()),
        ("COUPLING", "m fan-in 7 (max 5)")
    );
}
