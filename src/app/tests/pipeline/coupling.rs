//! Module-level coupling suppressions and the coupling-warning count.

use crate::app::coupling_metrics::count_coupling_warnings;
use crate::app::coupling_suppressions::ModuleCouplingSuppressions;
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
                breaches: Vec::new(),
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
                breaches: Vec::new(),
            },
        ],
        cycles: vec![],
        sdp_violations: vec![],
    }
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

/// `marker` in `file`, parsed as the source scan would.
fn marked(file: &str, marker: &str) -> HashMap<String, Vec<Suppression>> {
    let parsed = crate::adapters::suppression::qual_allow::parse_suppression(1, marker);
    HashMap::from([(file.to_string(), parsed.into_iter().collect())])
}

#[test]
fn a_pin_in_any_file_of_a_module_silences_it() {
    // A pin in any file of the `pipeline` module, a sub-module's included,
    // silences the module's instability; one in another module does not.
    let pin = "// qual:allow(coupling, max_instability=0.85) reason: \"orchestrator\"";
    let count = |file| coupling_warning_count(make_coupling_analysis(), &marked(file, pin));
    assert_eq!(
        coupling_warning_count(make_coupling_analysis(), &HashMap::new()),
        1
    );
    assert_eq!(count("pipeline.rs"), 0);
    assert_eq!(count("pipeline/stage.rs"), 0);
    assert_eq!(count("config.rs"), 1);
}

/// Open SDP findings when `marker` stands at the top of `marked_file`, in a
/// workspace where the stable `a` depends on the unstable `b`.
fn open_sdp(marked_file: &str, marker: &str) -> usize {
    open_sdp_under(&crate::config::Config::default(), marked_file, marker)
}

/// `open_sdp` under `config`.
fn open_sdp_under(config: &crate::config::Config, marked_file: &str, marker: &str) -> usize {
    let result = workspace_under(config, marked_file, marker);
    let sdp = crate::domain::findings::CouplingFindingKind::SdpViolation;
    let open = result
        .findings
        .coupling
        .iter()
        .filter(|f| !f.common.suppressed);
    open.filter(|f| f.kind == sdp).count()
}

/// The analysis of a workspace where the stable `a` depends on `b`, which depends
/// on `p` and `q`, with `marker` at the top of `marked_file`.
fn workspace_under(
    config: &crate::config::Config,
    marked_file: &str,
    marker: &str,
) -> crate::report::AnalysisResult {
    let files = [
        ("a.rs", "use crate::b::B; pub struct A;"),
        ("a/inner.rs", "pub struct Inner;"),
        ("b.rs", "use crate::p::P; use crate::q::Q; pub struct B;"),
        ("x.rs", "use crate::a::A; pub struct X;"),
        ("y.rs", "use crate::a::A; pub struct Y;"),
        ("p.rs", "pub struct P;"),
        ("q.rs", "pub struct Q;"),
    ];
    let code: Vec<(&str, String)> = files
        .iter()
        .map(|(path, code)| match *path == marked_file {
            true => (*path, format!("{marker}\n{code}")),
            false => (*path, code.to_string()),
        })
        .collect();
    let parse = |(path, code): &(&str, String)| {
        let syntax = syn::parse_file(code).unwrap();
        (path.to_string(), code.clone(), syntax)
    };
    let result = crate::app::pipeline::run_analysis(code.iter().map(parse).collect(), config);
    assert!(result.findings.orphan_suppressions.is_empty());
    result
}

#[test]
fn a_marker_for_sdp_on_either_module_silences_the_violation() {
    let sdp = "// qual:allow(coupling, sdp) reason: \"x\"";
    assert_eq!(open_sdp("p.rs", "// plain note"), 1);
    assert_eq!(open_sdp("b.rs", sdp), 0, "the module depended on");
    assert_eq!(
        open_sdp("a/inner.rs", sdp),
        0,
        "a file of the depending module"
    );
    let pin = "// qual:allow(coupling, max_instability=1) reason: \"x\"";
    assert_eq!(open_sdp("b.rs", pin), 1, "another kind");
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
            breaches: Vec::new(),
        }],
        cycles: vec![],
        sdp_violations: vec![],
    };

    let warnings = coupling_warning_count(analysis, &HashMap::new());
    assert_eq!(warnings, 0); // leaf excluded
}

#[test]
fn a_check_switched_off_reports_no_sdp_violation() {
    let mut config = crate::config::Config::default();
    config.coupling.check_sdp = false;
    assert_eq!(open_sdp_under(&config, "p.rs", "// plain note"), 0);
}

/// A module over the fan-out limit is reported for its fan-out, not for an
/// instability below the limit.
#[test]
fn a_breach_names_the_limit_it_exceeds() {
    use crate::domain::findings::{CouplingBreach, CouplingFindingDetails, CouplingLimit};
    let mut config = crate::config::Config::default();
    config.coupling.max_fan_out = 1;
    config.coupling.check_sdp = false;
    let result = workspace_under(&config, "p.rs", "// plain note");
    let breaches: Vec<_> = result
        .findings
        .coupling
        .iter()
        .filter_map(|f| match &f.details {
            CouplingFindingDetails::ThresholdExceeded {
                module_name,
                breach,
            } => Some((module_name.as_str(), *breach, f.common.message.clone())),
            _ => None,
        })
        .collect();
    let fan_out = CouplingBreach {
        limit: CouplingLimit::FanOut,
        value: 2.0,
        max: 1.0,
    };
    assert_eq!(breaches.len(), 1, "{breaches:?}");
    assert_eq!((breaches[0].0, breaches[0].1), ("b", fan_out));
    assert!(
        breaches[0].2.contains("fan-out 2 (max 1)"),
        "{}",
        breaches[0].2
    );
    assert_eq!(result.summary.coupling_warnings, 1);
}

/// Each limit a module exceeds is a finding of its own, and counted as one.
#[test]
fn every_limit_a_module_exceeds_counts() {
    let config = crate::config::sections::CouplingConfig {
        max_fan_out: 4,
        max_fan_in: 0,
        ..Default::default()
    };
    let mut analysis = make_coupling_analysis();
    analysis.metrics.truncate(1);
    let mut summary = Summary::from_results(&[]);
    count_coupling_warnings(
        Some(&mut analysis),
        &config,
        &ModuleCouplingSuppressions::build(&HashMap::new()),
        &mut summary,
    );
    let limits: Vec<_> = analysis.metrics[0]
        .breaches
        .iter()
        .map(|b| b.limit)
        .collect();
    use crate::domain::findings::CouplingLimit::*;
    assert_eq!(limits, [Instability, FanIn, FanOut]);
    assert_eq!(summary.coupling_warnings, 3);
}

/// A module nothing depends on has no instability to keep low, whatever the limit.
#[test]
fn a_leaf_module_never_exceeds_the_instability_limit() {
    let config = crate::config::sections::CouplingConfig {
        max_instability: -0.1,
        ..Default::default()
    };
    let mut analysis = make_coupling_analysis();
    analysis.metrics[0].afferent = 0;
    analysis.metrics[0].incoming.clear();
    let mut summary = Summary::from_results(&[]);
    count_coupling_warnings(
        Some(&mut analysis),
        &config,
        &ModuleCouplingSuppressions::build(&HashMap::new()),
        &mut summary,
    );
    use crate::domain::findings::CouplingLimit::Instability;
    let limits = |i: usize| {
        analysis.metrics[i]
            .breaches
            .iter()
            .map(|b| b.limit)
            .collect::<Vec<_>>()
    };
    assert_eq!(limits(0), []);
    assert_eq!(limits(1), [Instability]);
}

/// Two modules using each other are one circular dependency, named by both.
#[test]
fn a_cycle_between_modules_is_a_finding_naming_them() {
    let analysis = super::analysed_files(&[
        ("src/lib.rs", "pub mod a;\npub mod b;\n"),
        (
            "src/a.rs",
            "use crate::b::g;\n// qual:api\npub fn f() { g(); }\n",
        ),
        (
            "src/b.rs",
            "use crate::a::f;\n// qual:api\npub fn g() { f(); }\n",
        ),
    ]);
    let cycles: Vec<_> = analysis
        .findings
        .coupling
        .iter()
        .filter(|f| f.kind == crate::domain::findings::CouplingFindingKind::Cycle)
        .collect();
    assert_eq!(cycles.len(), 1, "{:?}", analysis.findings.coupling);
    let message = &cycles[0].common.message;
    let modules = message.strip_prefix("circular dependency: ");
    let modules = modules.unwrap_or_else(|| panic!("{message}"));
    let mut names: Vec<&str> = modules
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|name| !name.is_empty())
        .collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names, ["a", "b"], "{message}");
}
