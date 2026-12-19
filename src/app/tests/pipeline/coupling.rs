//! Module-level coupling suppressions and the coupling-warning count.

use crate::app::coupling_suppressions::{mark_coupling_blanket, ModuleCouplingSuppressions};
use crate::app::metrics::count_coupling_warnings;
use crate::findings::Suppression;
use crate::report::Summary;
use std::collections::HashMap;

// ── Coupling suppression tests ──────────────────────────────

fn make_coupling_analysis() -> crate::adapters::analyzers::coupling::CouplingAnalysis {
    crate::adapters::analyzers::coupling::CouplingAnalysis {
        metrics: vec![
            crate::adapters::analyzers::coupling::CouplingMetrics {
                module_name: "pipeline".to_string(),
                afferent: 1,
                efferent: 5,
                instability: 0.83,
                incoming: vec!["watch".to_string()],
                outgoing: vec![
                    "analyzer".to_string(),
                    "config".to_string(),
                    "findings".to_string(),
                    "report".to_string(),
                    "scope".to_string(),
                ],
                suppressed: false,
                warning: false,
            },
            crate::adapters::analyzers::coupling::CouplingMetrics {
                module_name: "config".to_string(),
                afferent: 3,
                efferent: 0,
                instability: 0.0,
                incoming: vec![
                    "analyzer".to_string(),
                    "pipeline".to_string(),
                    "watch".to_string(),
                ],
                outgoing: vec![],
                suppressed: false,
                warning: false,
            },
        ],
        cycles: vec![],
        sdp_violations: vec![],
        graph: crate::adapters::analyzers::coupling::ModuleGraph::default(),
    }
}

#[test]
fn test_mark_coupling_suppressions_marks_module() {
    let mut analysis = make_coupling_analysis();
    let sup = Suppression {
        spot: crate::domain::MarkerSpot::at(1),
        dimensions: vec![crate::findings::Dimension::Coupling],
        reason: Some("orchestrator module".to_string()),
        target: None,
    };
    let mut suppression_lines = std::collections::HashMap::new();
    suppression_lines.insert("pipeline.rs".to_string(), vec![sup]);

    mark_coupling_blanket(
        Some(&mut analysis),
        &ModuleCouplingSuppressions::build(&suppression_lines),
    );

    assert!(analysis.metrics[0].suppressed); // pipeline
    assert!(!analysis.metrics[1].suppressed); // config
}

/// Mark a `pipeline.rs`-line-1 suppression with `dims` against the standard
/// coupling analysis, and report whether its first metric got suppressed.
fn coupling_metric0_suppressed_by(dims: Vec<crate::findings::Dimension>) -> bool {
    let mut analysis = make_coupling_analysis();
    let mut suppression_lines = std::collections::HashMap::new();
    suppression_lines.insert(
        "pipeline.rs".to_string(),
        vec![Suppression {
            spot: crate::domain::MarkerSpot::at(1),
            dimensions: dims,
            reason: None,
            target: None,
        }],
    );
    mark_coupling_blanket(
        Some(&mut analysis),
        &ModuleCouplingSuppressions::build(&suppression_lines),
    );
    analysis.metrics[0].suppressed
}

#[test]
fn test_mark_coupling_suppressions_dimension_coverage() {
    use crate::findings::Dimension;
    // A wildcard (`qual:allow` with no dims) covers coupling; an unrelated
    // single dimension (iosp) does not. (label, dims, covers_coupling)
    let cases: &[(&str, &[Dimension], bool)] = &[
        ("wildcard (no dims) covers coupling", &[], true),
        (
            "iosp-only does not cover coupling",
            &[Dimension::Iosp],
            false,
        ),
    ];
    for (label, dims, covers) in cases {
        assert_eq!(
            coupling_metric0_suppressed_by(dims.to_vec()),
            *covers,
            "case {label}"
        );
    }
}

#[test]
fn test_mark_coupling_suppressions_submodule_file() {
    let mut analysis = crate::adapters::analyzers::coupling::CouplingAnalysis {
        metrics: vec![crate::adapters::analyzers::coupling::CouplingMetrics {
            module_name: "analyzer".to_string(),
            afferent: 3,
            efferent: 2,
            instability: 0.4,
            incoming: vec![],
            outgoing: vec![],
            suppressed: false,
            warning: false,
        }],
        cycles: vec![],
        sdp_violations: vec![],
        graph: crate::adapters::analyzers::coupling::ModuleGraph::default(),
    };
    let sup = Suppression {
        spot: crate::domain::MarkerSpot::at(1),
        dimensions: vec![crate::findings::Dimension::Coupling],
        reason: None,
        target: None,
    };
    let mut suppression_lines = std::collections::HashMap::new();
    // Suppression in a submodule file maps to the top-level module
    suppression_lines.insert("analyzer/visitor.rs".to_string(), vec![sup]);

    mark_coupling_blanket(
        Some(&mut analysis),
        &ModuleCouplingSuppressions::build(&suppression_lines),
    );

    assert!(analysis.metrics[0].suppressed); // analyzer suppressed
}

#[test]
fn test_mark_coupling_suppressions_none_analysis() {
    let suppression_lines = std::collections::HashMap::new();
    // Should not panic
    mark_coupling_blanket(None, &ModuleCouplingSuppressions::build(&suppression_lines));
}

/// The coupling-warning count for `analysis` under the default thresholds and
/// the given per-file suppressions.
fn coupling_warning_count(
    mut analysis: crate::adapters::analyzers::coupling::CouplingAnalysis,
    suppression_lines: &HashMap<String, Vec<Suppression>>,
) -> usize {
    let config = crate::config::sections::CouplingConfig::default();
    let mut summary = Summary::from_results(&[]);
    count_coupling_warnings(
        Some(&mut analysis),
        &config,
        &ModuleCouplingSuppressions::build(suppression_lines),
        &mut summary,
    );
    summary.coupling_warnings
}

#[test]
fn test_count_coupling_warnings_skips_suppressed() {
    // A blanket allow(coupling) in a file of the `pipeline` module silences it.
    let mut suppression_lines = std::collections::HashMap::new();
    suppression_lines.insert(
        "pipeline.rs".to_string(),
        vec![Suppression {
            spot: crate::domain::MarkerSpot::at(1),
            dimensions: vec![crate::findings::Dimension::Coupling],
            reason: Some("orchestrator".to_string()),
            target: None,
        }],
    );

    let warnings = coupling_warning_count(make_coupling_analysis(), &suppression_lines);
    assert_eq!(warnings, 0); // pipeline warning suppressed
}

#[test]
fn test_count_coupling_warnings_counts_unsuppressed() {
    let warnings = coupling_warning_count(make_coupling_analysis(), &HashMap::new());
    assert_eq!(warnings, 1); // pipeline exceeds threshold
}

#[test]
fn test_count_coupling_warnings_leaf_module_excluded() {
    let analysis = crate::adapters::analyzers::coupling::CouplingAnalysis {
        metrics: vec![crate::adapters::analyzers::coupling::CouplingMetrics {
            module_name: "watch".to_string(),
            afferent: 0, // leaf module
            efferent: 2,
            instability: 1.0,
            incoming: vec![],
            outgoing: vec!["config".to_string(), "pipeline".to_string()],
            suppressed: false,
            warning: false,
        }],
        cycles: vec![],
        sdp_violations: vec![],
        graph: crate::adapters::analyzers::coupling::ModuleGraph::default(),
    };

    let warnings = coupling_warning_count(analysis, &HashMap::new());
    assert_eq!(warnings, 0); // leaf excluded
}
