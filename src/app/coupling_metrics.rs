//! The coupling dimension at the pipeline level: run the analysis, decide which
//! limits each module exceeds, and count what is reported.

use crate::config::Config;
use crate::report::Summary;

/// Compute coupling analysis if enabled.
/// Integration: the analysis, then what the config leaves of it.
pub(super) fn compute_coupling(
    parsed: &[(String, String, syn::File)],
    config: &Config,
) -> Option<crate::adapters::analyzers::coupling::CouplingAnalysis> {
    let analyze = || crate::adapters::analyzers::coupling::analyze_coupling(parsed);
    let configured = |coupling| without_unchecked(coupling, config);
    config.coupling.enabled.then(analyze).map(configured)
}

/// The analysis without the SDP violations, if SDP is not checked.
/// Operation: one condition.
fn without_unchecked(
    mut coupling: crate::adapters::analyzers::coupling::CouplingAnalysis,
    config: &Config,
) -> crate::adapters::analyzers::coupling::CouplingAnalysis {
    if !config.coupling.check_sdp {
        coupling.sdp_violations.clear();
    }
    coupling
}

/// Count coupling warnings and update summary: one per limit a module
/// exceeds. Each module-level metric (instability / fan-in / fan-out) is
/// gated by a targeted `allow(coupling, …)`; leaf modules (afferent=0) are
/// instability-exempt.
/// Operation: iterates metrics, delegating the per-module decision.
pub(super) fn count_coupling_warnings(
    analysis: Option<&mut crate::adapters::analyzers::coupling::CouplingAnalysis>,
    config: &crate::config::sections::CouplingConfig,
    sups: &crate::app::coupling_suppressions::ModuleCouplingSuppressions,
    summary: &mut Summary,
) {
    let Some(analysis) = analysis else { return };
    for m in &mut analysis.metrics {
        m.breaches = module_breaches(m, config, sups);
        summary.coupling_warnings += m.breaches.len();
    }
    summary.coupling_cycles = analysis.cycles.len();
}

/// The limits a module exceeds that no marker excuses. A leaf module
/// (afferent = 0) has no instability to keep low.
/// Operation: per-limit checks reaching the suppression helper.
fn module_breaches(
    m: &crate::adapters::analyzers::coupling::CouplingMetrics,
    config: &crate::config::sections::CouplingConfig,
    sups: &crate::app::coupling_suppressions::ModuleCouplingSuppressions,
) -> Vec<crate::domain::findings::CouplingBreach> {
    use crate::domain::findings::{CouplingBreach, CouplingLimit};
    let checks = [
        (
            CouplingLimit::Instability,
            "max_instability",
            m.instability,
            config.max_instability,
        ),
        (
            CouplingLimit::FanIn,
            "max_fan_in",
            m.afferent as f64,
            config.max_fan_in as f64,
        ),
        (
            CouplingLimit::FanOut,
            "max_fan_out",
            m.efferent as f64,
            config.max_fan_out as f64,
        ),
    ];
    let open = |(limit, target, value, max): &(CouplingLimit, &str, f64, f64)| {
        let is_leaf = m.afferent == 0 && *limit == CouplingLimit::Instability;
        !is_leaf && value > max && !sups.suppresses(&m.module_name, target, Some(*value))
    };
    checks
        .into_iter()
        .filter(open)
        .map(|(limit, _, value, max)| CouplingBreach { limit, value, max })
        .collect()
}

/// Count SDP violations and update summary, excluding suppressed entries.
/// Operation: iteration + conditional counting, no own calls.
pub(super) fn count_sdp_violations(
    coupling: Option<&crate::adapters::analyzers::coupling::CouplingAnalysis>,
    config: &crate::config::sections::CouplingConfig,
    summary: &mut Summary,
) {
    let Some(coupling) = coupling else { return };
    if !config.check_sdp {
        return;
    }
    summary.sdp_violations = coupling
        .sdp_violations
        .iter()
        .filter(|v| !v.suppressed)
        .count();
}
