//! Typed Finding for the Coupling dimension.
//!
//! Coupling produces three finding shapes: circular dependencies, SDP
//! (Stable-Dependency-Principle) violations, and per-module threshold
//! breaches (instability, fan-in, fan-out), one finding per limit.
//! Per-module metric values (afferent/efferent/instability) live on the
//! dimension state struct, not here — the Finding only carries what's
//! needed to act on it.

use crate::domain::Finding;

/// Sub-category of Coupling finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CouplingFindingKind {
    Cycle,
    SdpViolation,
    ThresholdExceeded,
    /// Structural binary check on the Coupling side: OI (orphaned impl),
    /// SIT (single-impl trait), DEH (downcast escape hatch), IET
    /// (inconsistent error types). The exact rule lives in
    /// `common.rule_id` and `details::Structural`.
    Structural,
}

/// Per-variant detail for a Coupling finding.
#[derive(Debug, Clone, PartialEq)]
pub enum CouplingFindingDetails {
    Cycle {
        modules: Vec<String>,
    },
    SdpViolation {
        from_module: String,
        to_module: String,
        from_instability: f64,
        to_instability: f64,
    },
    ThresholdExceeded {
        module_name: String,
        breach: CouplingBreach,
    },
    /// Structural binary check (OI/SIT/DEH/IET). `code` is the short
    /// identifier (e.g. `OI`); `detail` is the human-readable text.
    Structural {
        item_name: String,
        code: String,
        detail: String,
    },
}

/// A limit of `[coupling]` a module can exceed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CouplingLimit {
    Instability,
    FanIn,
    FanOut,
}

/// The most decimals an instability is shown with.
const MAX_DIGITS: usize = 7;

/// A limit a module exceeds: which one, the module's value and the limit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CouplingBreach {
    pub limit: CouplingLimit,
    pub value: f64,
    pub max: f64,
}

impl CouplingBreach {
    /// `fan-out 7 (max 6)`, `instability 0.92 (max 0.80)`. An instability gets
    /// two decimals, or as many more as it takes not to read like its limit.
    pub fn describe(&self) -> String {
        let (value, max) = (self.value, self.max);
        let apart = |digits: &usize| format!("{value:.digits$}") != format!("{max:.digits$}");
        let digits = (2..=MAX_DIGITS).find(apart).unwrap_or(MAX_DIGITS);
        match self.limit {
            CouplingLimit::Instability => {
                format!("instability {value:.digits$} (max {max:.digits$})")
            }
            CouplingLimit::FanIn => format!("fan-in {value} (max {max})"),
            CouplingLimit::FanOut => format!("fan-out {value} (max {max})"),
        }
    }
}

/// Coupling finding — cycle, SDP violation, or threshold breach.
#[derive(Debug, Clone, PartialEq)]
pub struct CouplingFinding {
    /// Common metadata.
    pub common: Finding,
    /// Which Coupling sub-category triggered.
    pub kind: CouplingFindingKind,
    /// Per-variant detail.
    pub details: CouplingFindingDetails,
}
