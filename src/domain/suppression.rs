//! Suppression value objects.
//!
//! A `Suppression` is the parsed, framework-free representation of a
//! `// qual:allow(…)` comment (or the legacy `// iosp:allow` form).
//! The actual comment parsing lives in `src/adapters/suppression/qual_allow.rs`;
//! `crate::findings::{Dimension, Suppression}` re-exports these domain types
//! for existing call sites.

use crate::domain::marker_spot::MarkerSpot;
use crate::domain::suppression_target::SuppressionTarget;
use crate::domain::Dimension;

/// A parsed suppression that applies on a specific source line.
#[derive(Debug, Clone, PartialEq)]
pub struct Suppression {
    /// Where the comment stands and what it stands above.
    pub spot: MarkerSpot,
    /// Which dimensions to suppress; the parser always names at least one.
    pub dimensions: Vec<Dimension>,
    /// Optional human-readable reason.
    pub reason: Option<String>,
    /// The ONE finding-kind the suppression targets within its (single)
    /// dimension — `allow(srp, file_length=400)`. `None` only for
    /// `allow(iosp)`, as IOSP has a single kind: the parser rejects an
    /// untargeted marker for every other dimension.
    pub target: Option<SuppressionTarget>,
}

impl Suppression {
    /// Construct a suppression without a target: `allow(iosp)`, the one
    /// dimension without kinds to name.
    pub fn blanket(line: usize, dimensions: Vec<Dimension>, reason: Option<String>) -> Self {
        Self {
            spot: MarkerSpot::at(line),
            dimensions,
            reason,
            target: None,
        }
    }

    /// Check if this suppression covers a given dimension.
    pub fn covers(&self, dim: Dimension) -> bool {
        self.dimensions.contains(&dim)
    }

    /// Whether this suppression silences `dim`'s `target_name` finding at the
    /// given metric `value`. A suppression without a target (`allow(iosp)`)
    /// names no kind, so it silences none. A metric pin silences only while
    /// `value <= pin` — above the pin it re-fires; a boolean target silences
    /// by name. `value` is `None` for findings that carry no metric.
    /// Operation: dimension + target dispatch, no own calls beyond `covers`.
    pub fn suppresses(&self, dim: Dimension, target_name: &str, value: Option<f64>) -> bool {
        if !self.covers(dim) {
            return false;
        }
        match &self.target {
            None => false,
            Some(t) if t.name() == target_name => match t {
                // A metric pin silences only while the finding's value stays
                // at or below it; a finding that carries no value cannot be
                // matched by a metric pin (so a metric target never silences
                // a value-less finding).
                SuppressionTarget::Metric { pin, .. } => value.is_some_and(|v| v <= *pin),
                SuppressionTarget::Boolean { .. } => true,
            },
            Some(_) => false,
        }
    }
}
