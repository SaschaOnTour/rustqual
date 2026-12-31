//! Which limit a finding exceeds, for complexity and coupling: two findings of
//! one function or module are told apart by it.
use super::*;
use crate::domain::analysis_data::ModuleCouplingRecord;
use crate::domain::findings::{
    ComplexityFinding, ComplexityFindingKind, CouplingBreach, CouplingLimit,
};
use crate::domain::{AnalysisFindings, Finding, Severity};

fn finding(
    kind: ComplexityFindingKind,
    metric_value: usize,
    threshold: usize,
) -> ComplexityFinding {
    let common = Finding {
        file: "lib.rs".into(),
        line: 2,
        column: None,
        rule_id: kind.meta().rule_id.into(),
        message: format!("{} {metric_value} in f", kind.meta().description),
        severity: Severity::Medium,
        suppressed: false,
    };
    ComplexityFinding {
        function_at: crate::domain::FunctionPlace::default(),
        function: String::new(),
        common,
        kind,
        metric_value,
        threshold,
    }
}

#[test]
fn each_complexity_finding_names_its_limit() {
    let mut analysis = make_analysis(vec![]);
    analysis.findings = AnalysisFindings {
        complexity: vec![
            finding(ComplexityFindingKind::Cognitive, 16, 15),
            finding(ComplexityFindingKind::Cyclomatic, 17, 10),
        ],
        ..Default::default()
    };
    let v = json_value(&analysis);
    let entries = v["complexity_findings"]
        .as_array()
        .expect("section present");
    let read = |e: &serde_json::Value| (e["kind"].clone(), e["value"].clone(), e["max"].clone());
    let read: Vec<_> = entries.iter().map(read).collect();
    let expected = [
        ("cognitive_complexity".into(), 16.into(), 15.into()),
        ("cyclomatic_complexity".into(), 17.into(), 10.into()),
    ];
    assert_eq!(read, expected, "{v}");
    let first = &entries[0];
    assert_eq!(
        (&first["file"], &first["line"]),
        (&"lib.rs".into(), &2.into())
    );
    assert_eq!(first["message"], "cognitive complexity 16 in f", "{v}");
}

#[test]
fn no_complexity_finding_leaves_the_section_out() {
    let v = json_value(&make_analysis(vec![]));
    assert!(v.get("complexity_findings").is_none(), "{v}");
}

/// A module record named `name` with the given breaches.
fn module(name: &str, breaches: Vec<CouplingBreach>) -> ModuleCouplingRecord {
    ModuleCouplingRecord {
        module_name: name.into(),
        afferent: 1,
        efferent: 9,
        instability: 0.9,
        incoming: vec![],
        outgoing: vec![],
        breaches,
    }
}

/// A module names the limits it exceeds, so a client can tell a fan-out from
/// an instability finding; a module over none carries no list.
#[test]
fn a_coupling_module_names_the_limit_it_exceeds() {
    let fan_out = CouplingBreach {
        limit: CouplingLimit::FanOut,
        value: 9.0,
        max: 6.0,
    };
    let mut analysis = make_analysis(vec![]);
    analysis.data.modules = vec![module("modA", vec![fan_out]), module("modB", vec![])];
    let v = json_value(&analysis);
    let modules = &v["coupling"]["modules"];
    let breach = &modules[0]["breaches"][0];
    assert_eq!(breach["limit"], "fan_out", "{v}");
    assert_eq!(breach["value"], 9.0, "{v}");
    assert_eq!(breach["max"], 6.0, "{v}");
    assert!(modules[1].get("breaches").is_none(), "{v}");
}

/// Each limit has its own stable name in JSON.
#[test]
fn every_limit_has_its_json_name() {
    let breach = |limit| CouplingBreach {
        limit,
        value: 2.0,
        max: 1.0,
    };
    let limits = [
        CouplingLimit::Instability,
        CouplingLimit::FanIn,
        CouplingLimit::FanOut,
    ];
    let mut analysis = make_analysis(vec![]);
    analysis.data.modules = vec![module("m", limits.map(breach).to_vec())];
    let v = json_value(&analysis);
    let names = v["coupling"]["modules"][0]["breaches"].as_array().unwrap();
    let names: Vec<_> = names.iter().map(|b| b["limit"].clone()).collect();
    assert_eq!(names, ["instability", "fan_in", "fan_out"], "{v}");
}
