//! Module-keyed, target-aware coupling suppression.
//!
//! Coupling markers are MODULE-GLOBAL: `// qual:allow(coupling, target)` in
//! any file of a module applies to that whole module. Each marker silences one
//! kind (a bare `allow(coupling)` is rejected by the parser): `max_fan_in` / `max_fan_out` / `max_instability` (metric pins) or
//! `sdp` (boolean). Cycles are never suppressible.

use std::collections::HashMap;

use crate::adapters::analyzers::coupling::CouplingAnalysis;
use crate::adapters::shared::file_to_module::file_to_module;
use crate::findings::{Dimension, Suppression};

/// Coupling suppressions grouped by the module they apply to.
pub(crate) struct ModuleCouplingSuppressions {
    by_module: HashMap<String, Vec<Suppression>>,
}

impl ModuleCouplingSuppressions {
    /// Build from per-file suppression lines, keeping only coupling markers and
    /// mapping each file to its module.
    /// Operation: grouping via closures.
    pub(crate) fn build(suppression_lines: &HashMap<String, Vec<Suppression>>) -> Self {
        let mut by_module: HashMap<String, Vec<Suppression>> = HashMap::new();
        suppression_lines.iter().for_each(|(path, sups)| {
            let module = file_to_module(path);
            sups.iter()
                .filter(|s| s.covers(Dimension::Coupling))
                .for_each(|s| {
                    by_module.entry(module.clone()).or_default().push(s.clone());
                });
        });
        Self { by_module }
    }

    /// Whether `module`'s `target` finding at `value` is silenced by a
    /// matching marker.
    /// Operation: lookup + any.
    pub(crate) fn suppresses(&self, module: &str, target: &str, value: Option<f64>) -> bool {
        self.by_module.get(module).is_some_and(|v| {
            v.iter()
                .any(|s| s.suppresses(Dimension::Coupling, target, value))
        })
    }
}

/// Suppress SDP violations whose source/target module carries
/// `allow(coupling, sdp)`.
/// Operation: iterates violations applying the sdp target.
pub(crate) fn mark_sdp_target_suppressions(
    analysis: &mut CouplingAnalysis,
    sups: &ModuleCouplingSuppressions,
) {
    analysis.sdp_violations.iter_mut().for_each(|v| {
        if sups.suppresses(&v.from_module, "sdp", None)
            || sups.suppresses(&v.to_module, "sdp", None)
        {
            v.suppressed = true;
        }
    });
}
