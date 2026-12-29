//! `app::projection` for the secondary passes (coupling, SRP, structural,
//! data, DRY). Pins the filter predicates (`warning && !suppressed`, the
//! `dimension ==` selectors), the structural rule-id prefix (`srp`/`coupling`
//! match arms), and the per-group projection helpers against `-> vec![]`.
use crate::adapters::analyzers::coupling::{CouplingAnalysis, CouplingMetrics};
use crate::adapters::analyzers::dry::fragments::{FragmentEntry, FragmentGroup};
use crate::adapters::analyzers::dry::match_patterns::{RepeatedMatchEntry, RepeatedMatchGroup};
use crate::adapters::analyzers::structural::{
    StructuralAnalysis, StructuralWarning, StructuralWarningKind,
};
use crate::app::projection::{
    project_coupling, project_data, project_dry, project_srp, FunctionNames,
};
use crate::app::secondary::SecondaryResults;
use crate::domain::findings::{CouplingFindingKind, DryFindingKind, SrpFindingKind};
use crate::findings::Dimension;

/// A module with `breaches`, each a limit it exceeds.
fn metric(name: &str, breaches: &[crate::domain::findings::CouplingLimit]) -> CouplingMetrics {
    let breach = |&limit| crate::domain::findings::CouplingBreach {
        limit,
        value: 9.0,
        max: 6.0,
    };
    CouplingMetrics {
        module_name: name.into(),
        afferent: 1,
        efferent: 9,
        instability: 0.9,
        incoming: vec![],
        outgoing: vec![],
        breaches: breaches.iter().map(breach).collect(),
    }
}

fn coupling_with(metrics: Vec<CouplingMetrics>) -> CouplingAnalysis {
    CouplingAnalysis {
        metrics,
        cycles: vec![],
        sdp_violations: vec![],
    }
}

fn structural_warning(dim: Dimension, kind: StructuralWarningKind) -> StructuralAnalysis {
    StructuralAnalysis {
        warnings: vec![StructuralWarning {
            function_column: None,
            file: "src/x.rs".into(),
            line: 10,
            name: "Foo".into(),
            kind,
            dimension: dim,
            suppressed: false,
        }],
    }
}

#[test]
fn project_coupling_gives_one_finding_per_breach() {
    // Each limit a module exceeds is a ThresholdExceeded finding of its own; a
    // marker that excuses one leaves it out of `breaches`.
    use crate::domain::findings::CouplingLimit::{FanIn, FanOut};
    let coupling = coupling_with(vec![metric("live", &[FanIn, FanOut]), metric("quiet", &[])]);
    let breaches = project_coupling(Some(&coupling), None)
        .into_iter()
        .filter(|f| matches!(f.kind, CouplingFindingKind::ThresholdExceeded))
        .count();
    assert_eq!(breaches, 2, "one per limit of the module that exceeds two");
}

#[test]
fn project_coupling_takes_only_coupling_dimension_structural_warnings() {
    // A structural warning carrying `dimension == Coupling` projects into a
    // Structural coupling finding with a `coupling/structural/...` rule id.
    // Pins the `w.dimension == Coupling` selector and the `Coupling` match arm
    // in `structural_pieces`.
    let structural = structural_warning(
        Dimension::Coupling,
        StructuralWarningKind::DowncastEscapeHatch,
    );
    let findings = project_coupling(None, Some(&structural));
    let s = findings
        .iter()
        .find(|f| matches!(f.kind, CouplingFindingKind::Structural))
        .expect("structural coupling finding");
    assert!(
        s.common.rule_id.starts_with("coupling/structural/"),
        "rule_id keyed by the Coupling arm, got {}",
        s.common.rule_id
    );
}

#[test]
fn project_srp_takes_only_srp_dimension_structural_warnings() {
    // Mirror for SRP: a `dimension == Srp` structural warning projects into a
    // Structural SRP finding with a `srp/structural/...` rule id. Pins the
    // `w.dimension == Srp` selector and the `Srp` match arm.
    let structural = structural_warning(Dimension::Srp, StructuralWarningKind::SelflessMethod);
    let findings = project_srp(None, Some(&structural), &FunctionNames::new(&[]));
    let s = findings
        .iter()
        .find(|f| matches!(f.kind, SrpFindingKind::Structural))
        .expect("structural srp finding");
    assert!(
        s.common.rule_id.starts_with("srp/structural/"),
        "rule_id keyed by the Srp arm, got {}",
        s.common.rule_id
    );
}

#[test]
fn project_data_emits_one_module_record_per_metric() {
    // Guards `project_modules` against `-> vec![]`.
    use crate::domain::findings::CouplingLimit::FanOut;
    let coupling = coupling_with(vec![metric("m", &[FanOut]), metric("calm", &[])]);
    let data = project_data(
        &[],
        Some(&coupling),
        None,
        &crate::config::Config::default(),
    );
    let warned: Vec<bool> = data
        .modules
        .iter()
        .map(|m| !m.breaches.is_empty())
        .collect();
    assert_eq!(warned, [true, false], "one ModuleCouplingRecord per metric");
}

fn empty_secondary() -> SecondaryResults {
    SecondaryResults {
        stale_markers: Vec::new(),
        coupling: None,
        duplicates: vec![],
        dead_code: vec![],
        dead_types: vec![],
        unread_fields: vec![],
        fragments: vec![],
        boilerplate: vec![],
        wildcard_warnings: vec![],
        repeated_matches: vec![],
        srp: None,
        tq: None,
        structural: None,
    }
}

#[test]
fn project_dry_emits_fragment_and_repeated_match_findings() {
    // Guards `project_fragment_group` and `project_repeated_match_group` against
    // `-> vec![]`. A fragment group with two entries and a repeated-match group
    // with two entries each project one finding per entry.
    let mut secondary = empty_secondary();
    let place = |function: usize, name: &str, start_line: usize| FragmentEntry {
        function_at: (0, 0),
        function,
        qualified_name: name.into(),
        file: "src/x.rs".into(),
        start_line,
        start_column: 0,
        end_line: start_line + 7,
        first_stmt: 0,
        overlap_stmt: None,
    };
    secondary.fragments = vec![FragmentGroup {
        entries: vec![place(1, "m::a", 1), place(2, "m::b", 20)],
        statement_count: 6,
        suppressed: false,
        context: None,
        used_markers: vec![],
    }];
    secondary.repeated_matches = vec![RepeatedMatchGroup {
        enum_name: "E".into(),
        entries: vec![
            RepeatedMatchEntry {
                function_at: (0, 0),
                file: "src/x.rs".into(),
                line: 3,
                column: 0,
                function_name: "f".into(),
                arm_count: 4,
            },
            RepeatedMatchEntry {
                function_at: (0, 0),
                file: "src/x.rs".into(),
                line: 40,
                column: 0,
                function_name: "g".into(),
                arm_count: 4,
            },
        ],
        suppressed: false,
    }];
    let findings = project_dry(&secondary, &FunctionNames::new(&[]));
    let fragments = findings
        .iter()
        .filter(|f| matches!(f.kind, DryFindingKind::Fragment))
        .count();
    let repeated = findings
        .iter()
        .filter(|f| matches!(f.kind, DryFindingKind::RepeatedMatch))
        .count();
    assert_eq!(fragments, 2, "one fragment finding per entry");
    assert_eq!(repeated, 2, "one repeated-match finding per entry");
}
