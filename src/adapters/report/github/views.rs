//! Per-section View structs for the github reporter. Each row holds
//! the data needed to format one `::level file=,line=::msg`
//! annotation; `publish` formats them into the final block.
//!
//! `GithubDetailRow<D>` + `GithubDetailListView<D>` is the shared shape
//! for DRY, SRP, Coupling, Test Quality and Architecture — the payload is
//! whatever the dimension needs beyond the common fields (a `details`
//! enum, nothing, or the rule id). Type aliases
//! preserve the public per-dim names while collapsing the redundant
//! row-struct definitions.

use crate::domain::findings::{
    ComplexityFindingKind, CouplingFindingDetails, DryFindingDetails, SrpFindingDetails,
};
use crate::domain::Severity;

pub struct GithubIospView {
    pub(crate) rows: Vec<GithubIospRow>,
}

pub struct GithubIospRow {
    pub(crate) file: String,
    pub(crate) line: usize,
    /// 1-based, `None` where the finding carries none.
    pub(crate) column: Option<usize>,
    pub(crate) severity: Severity,
    pub(crate) logic_locations: Vec<(String, usize)>,
    pub(crate) call_locations: Vec<(String, usize)>,
    pub(crate) effort_score: Option<f64>,
}

pub struct GithubComplexityView {
    pub(crate) rows: Vec<GithubComplexityRow>,
}

pub struct GithubComplexityRow {
    pub(crate) file: String,
    pub(crate) line: usize,
    /// 1-based, `None` where the finding carries none.
    pub(crate) column: Option<usize>,
    pub(crate) kind: ComplexityFindingKind,
    pub(crate) message: String,
}

pub struct GithubDetailRow<D> {
    pub(crate) file: String,
    pub(crate) line: usize,
    /// 1-based, `None` where the finding carries none.
    pub(crate) column: Option<usize>,
    pub(crate) severity: Severity,
    pub(crate) details: D,
    pub(crate) fallback_message: String,
}

pub struct GithubDetailListView<D> {
    pub(crate) rows: Vec<GithubDetailRow<D>>,
}

pub type GithubDryView = GithubDetailListView<DryFindingDetails>;

pub type GithubSrpRow = GithubDetailRow<SrpFindingDetails>;
pub type GithubSrpView = GithubDetailListView<SrpFindingDetails>;

pub type GithubCouplingRow = GithubDetailRow<CouplingFindingDetails>;
pub type GithubCouplingView = GithubDetailListView<CouplingFindingDetails>;

/// Test-quality rows need nothing beyond the finding's message.
pub type GithubTqView = GithubDetailListView<()>;

/// Architecture rows carry the rule id as their details payload.
pub type GithubArchitectureView = GithubDetailListView<String>;
