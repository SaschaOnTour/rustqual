//! Per-dimension suppression window widths — the single source of
//! truth shared by the marking pipeline and the orphan detector.
//!
//! Each constant describes how far above a finding a
//! `// qual:allow(...)` marker can sit and still count as suppressing
//! it. The marking code (`app::metrics::mark_*`,
//! `app::structural_metrics::mark_*`, `app::tq_metrics::mark_*`,
//! `domain::MarkerSpot::reaches`) and the
//! orphan detector (`app::orphan_suppressions`) both read from this
//! module. Without that sharing the two paths would drift — the
//! marker would suppress a finding that the orphan detector then
//! reports as orphan (or vice versa).
//!
//! A window counts from the name of the item the marker stands above, so
//! attributes cost nothing, and ends where another item begins: see
//! `domain::MarkerSpot`.

/// Default window for IOSP violations, Complexity warnings, and the
/// majority of DRY findings (duplicates, fragments, boilerplate,
/// repeated matches).
pub(crate) const DEFAULT: usize = crate::findings::ANNOTATION_WINDOW;

/// SRP struct + parameter warnings.
pub(crate) const SRP_STRUCT_PARAM: usize = 5;

/// Test-quality warnings. Matches the hard-coded `5` in
/// `app::tq_metrics::mark_tq_suppressions`.
pub(crate) const TQ: usize = 5;

/// Structural binary-check warnings (OI, SIT, DEH, IET, BTC, SLM, NMS).
/// Matches the hard-coded `5` in
/// `app::structural_metrics::mark_structural_suppressions`.
pub(crate) const STRUCTURAL: usize = 5;

/// Wildcard-import warnings. Tightest window: a marker directly above the
/// `use mod::*;`.
/// `app::metrics::mark_wildcard_suppressions` enforces the same.
pub(crate) const WILDCARD: usize = 1;
