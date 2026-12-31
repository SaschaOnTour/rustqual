//! Per-section View structs for the HTML reporter.
//!
//! Each `build_*` projects its input slice into one of these structs —
//! pure data, no markup. The matching `format_*_section` helper then
//! takes the View and produces the HTML string. publish orchestrates.

// ── IOSP ───────────────────────────────────────────────────────────

/// Finding-side IOSP data: for each violation, the joined detail rows.
/// Keyed by where the function's name stands: two can share a line.
pub struct HtmlIospView {
    pub findings: Vec<HtmlIospFindingRow>,
}

pub struct HtmlIospFindingRow {
    pub function_at: crate::domain::FunctionPlace,
    pub logic_summary: String, // pre-joined "if (line N), for (line M)"
    pub call_summary: String,  // pre-joined "helper (line N)"
}

/// Function-side IOSP data: per-function classification + severity.
pub struct HtmlIospDataView {
    pub violations: Vec<HtmlIospFunctionRow>,
}

pub struct HtmlIospFunctionRow {
    pub qualified_name: String,
    pub file: String,
    pub line: usize,
    /// Where its name stands: what its finding names.
    pub place: crate::domain::FunctionPlace,
    pub severity_class: &'static str, // "severity-high" / "" / etc.
    pub severity_label: &'static str, // "High" / "—" / etc.
    pub effort: String,               // "{e:.1}" or empty
}

// ── Complexity ────────────────────────────────────────────────────

/// Finding-side complexity data: just the (function, line, kind) key of each
/// finding. publish matches them against the data-side function rows.
pub struct HtmlComplexityView {
    pub flagged_keys: Vec<HtmlComplexityKey>,
}

pub struct HtmlComplexityKey {
    /// Where the function's name stands: two functions can share a line.
    pub function_at: crate::domain::FunctionPlace,
    /// The function's line, or for a magic number the number's own line.
    pub line: usize,
    pub kind: crate::domain::findings::ComplexityFindingKind,
}

/// Function-side complexity data: per-function metrics. publish shows
/// what of them the flagged_keys report.
pub struct HtmlComplexityDataView {
    pub functions: Vec<HtmlComplexityFunctionRow>,
}

pub struct HtmlComplexityFunctionRow {
    pub qualified_name: String,
    pub file: String,
    pub line: usize,
    /// Where its name stands: what its findings name.
    pub place: crate::domain::FunctionPlace,
    pub cognitive: usize,
    pub cyclomatic: usize,
    pub max_nesting: usize,
    pub function_lines: usize,
    pub parameter_count: usize,
    /// What the values above are measured against.
    pub limits: crate::domain::analysis_data::FunctionLimits,
    /// Each magic number with its line, whether reported or not.
    pub magic_numbers: Vec<(String, usize)>,
    pub unsafe_blocks: usize,
    /// `unwrap`, `expect`, `panic!`/`unreachable!`, `todo!`/`unimplemented!`.
    pub error_counts: [usize; 4],
}

// ── DRY ───────────────────────────────────────────────────────────

pub struct HtmlDryView {
    pub duplicate_groups: Vec<DryGroupRow>,
    pub fragment_groups: Vec<DryGroupRow>,
    pub repeated_match_groups: Vec<DryGroupRow>,
    pub dead_code: Vec<DeadCodeRow>,
    pub boilerplate: Vec<BoilerplateRow>,
    pub wildcards: Vec<WildcardRow>,
}

// DRY row types live in `report::projections::dry` and are shared.
pub(crate) use crate::adapters::report::projections::dry::{
    BoilerplateRow, DeadCodeRow, DryGroupRow, WildcardRow,
};

// ── SRP ───────────────────────────────────────────────────────────

pub struct HtmlSrpView {
    pub struct_warnings: Vec<SrpStructRow>,
    pub module_warnings: Vec<SrpModuleRow>,
    pub param_warnings: Vec<SrpParamRow>,
    pub name_warnings: Vec<SrpNameRow>,
    pub structural_rows: Vec<HtmlStructuralRow>,
}

// SRP row types live in `report::projections::srp` and are re-exported below.
pub(crate) use crate::adapters::report::projections::srp::{
    SrpModuleRow, SrpNameRow, SrpParamRow, SrpStructRow,
};

// ── Coupling ─────────────────────────────────────────────────────

pub struct HtmlCouplingView {
    pub cycle_paths: Vec<Vec<String>>,
    pub sdp_violations: Vec<SdpViolationRow>,
    pub structural_rows: Vec<HtmlStructuralRow>,
}

// SDP violation row shared via `report::projections::coupling`.
pub(crate) use crate::adapters::report::projections::coupling::SdpViolationRow;

pub struct HtmlCouplingDataView {
    pub modules: Vec<HtmlCouplingModuleRow>,
}

pub struct HtmlCouplingModuleRow {
    pub name: String,
    pub afferent: usize,
    pub efferent: usize,
    pub instability: f64,
    /// Each limit the module exceeds, as `fan-out 7 (max 6)`.
    pub breaches: Vec<String>,
}

// ── Structural (cross-dim, shared between SrpView and CouplingView) ─
// `StructuralRow` lives in `report::projections::srp` and is shared
// across reporters. Aliased here for the html sections to use without
// further qualification.

pub(crate) use crate::adapters::report::projections::srp::StructuralRow as HtmlStructuralRow;

// ── Test Quality ─────────────────────────────────────────────────

pub struct HtmlTqView {
    pub warnings: Vec<TqRow>,
}

// TQ row shared via `report::projections::tq`.
pub(crate) use crate::adapters::report::projections::tq::TqRow;

// ── Architecture ────────────────────────────────────────────────

pub struct HtmlArchitectureView {
    pub findings: Vec<crate::adapters::report::projections::architecture::ArchitectureRow>,
}
