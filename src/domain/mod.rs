//! Pure domain concepts of rustqual.
//!
//! The `domain` module holds framework-free value types that describe the
//! language of code-quality analysis: dimensions, severities, suppressions.
//! No `syn`, no I/O, no external libraries beyond `serde` derives — these
//! types are the shared vocabulary used by every layer.
//!
//! New Domain types land here as the Clean-Architecture refactor progresses.
//! Phase 1 introduces `Dimension`, `Severity`, `Suppression`.

pub mod analysis_data;
pub mod dimension;
pub mod finding;
pub mod findings;
pub mod function_place;
pub mod marker_spot;
pub mod rule_cards;
pub mod score;
pub mod severity;
pub mod suppression;
pub mod suppression_target;

pub use analysis_data::AnalysisData;
pub use dimension::Dimension;
pub use finding::Finding;
pub use findings::AnalysisFindings;
pub use function_place::FunctionPlace;
pub use marker_spot::{InnerItem, MarkerSpot};
pub use score::PERCENTAGE_MULTIPLIER;
pub use severity::Severity;
pub use suppression::Suppression;
pub use suppression_target::{target_kind, target_names, SuppressionTarget, TargetKind};

#[cfg(test)]
mod tests;
