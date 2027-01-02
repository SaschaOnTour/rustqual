//! Orphan-suppression Finding type.
//!
//! Cross-cutting Finding produced when a `// qual:allow(...)` marker should
//! be reported: it is *stale* (matched no finding in its window — a stale or
//! misplaced suppression) or *too-loose* (a metric pin sitting further above
//! the value it covers than `pin_headroom` allows). Lives in `domain::findings`
//! alongside the per-dimension Finding types so the Reporter port can
//! treat orphan rendering as a compile-time-required projection
//! (`ReporterImpl::OrphanView` + `build_orphans`), preventing future
//! reporters from silently omitting orphan output.

use crate::domain::{Dimension, SuppressionTarget};

/// Why a `// qual:allow(...)` marker is being reported. A *stale* marker
/// matched no finding (or is malformed); a *too-loose* marker is a metric
/// pin parked further above the value it covers than `pin_headroom` allows.
/// The two render with different lead words so the author knows whether to
/// delete the marker or merely tighten its pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OrphanKind {
    /// Marker matched no finding of its (dimension, target) — stale or
    /// misplaced. Also used for malformed markers surfaced via the
    /// invalid-marker side-channel.
    #[default]
    Stale,
    /// A metric pin that *does* cover a finding, but sits more than
    /// `pin_headroom` above that finding's value — tighten or remove.
    PinTooLoose,
    /// The same marker stands again, nearer to the same item, and does the
    /// work — remove this one.
    Duplicate,
}

impl OrphanKind {
    /// Lead word for human reports: `stale` for an unmatched/malformed marker,
    /// `too-loose` for a metric pin above its headroom. Centralised so every
    /// reporter renders the same word for the same kind.
    pub fn status_word(self) -> &'static str {
        self.words().0
    }

    /// Stable snake_case token for structured output (JSON/AI), so machine
    /// consumers can branch on the remedy — `stale` → delete the marker,
    /// `too_loose` → tighten the pin — without parsing the human message.
    pub fn json_kind(self) -> &'static str {
        self.words().1
    }

    /// The word for people and the token for machines, in one place.
    /// Operation: one match, no own calls.
    fn words(self) -> (&'static str, &'static str) {
        match self {
            OrphanKind::Stale => ("stale", "stale"),
            OrphanKind::PinTooLoose => ("too-loose", "too_loose"),
            OrphanKind::Duplicate => ("duplicate", "duplicate"),
        }
    }
}

/// Which annotation the reported marker is. `qual:allow` carries a dimension
/// scope and optional target; `qual:api` and `qual:test_helper` are bare
/// markers that silence DRY-002 (dead code) plus TQ-003 (untested) — they go
/// stale once production calls the function they guard, at which point the
/// "nothing calls it" excuse is spent and the marker only hides future rot.
/// Being tested is deliberately not part of the test: TQ-003 fires only for
/// functions that already have production callers, so demanding it too would
/// let a spent marker keep hiding a real finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MarkerKind {
    /// `// qual:allow(dim[, target])` — a targeted or blanket suppression.
    #[default]
    Allow,
    /// `// qual:api` — public-API exclusion.
    Api,
    /// `// qual:test_helper` — test-helper exclusion.
    TestHelper,
    /// `// qual:allow(unsafe)` — the CX-006 exclusion, reported only where it
    /// stands twice.
    AllowUnsafe,
}

impl MarkerKind {
    /// Stable snake_case token for structured output (JSON/AI), so machine
    /// consumers can tell a bare `qual:api` marker — which carries no
    /// dimensions and no target — from a blanket `qual:allow`.
    /// Operation: variant → token, no own calls.
    pub fn json_kind(self) -> &'static str {
        match self {
            MarkerKind::Allow => "allow",
            MarkerKind::Api => "api",
            MarkerKind::TestHelper => "test_helper",
            MarkerKind::AllowUnsafe => "allow_unsafe",
        }
    }
}

/// A `// qual:allow(...)` marker that should be reported: a stale/misplaced
/// suppression, or a metric pin that is looser than it needs to be.
///
/// (No `Eq`: `target` carries a metric pin (`f64`), which is `PartialEq` only.)
#[derive(Debug, Clone, PartialEq)]
pub struct OrphanSuppression {
    /// Which annotation this is — decides how the marker renders and, for
    /// `Api`/`TestHelper`, that there is no dimension scope to print.
    pub marker: MarkerKind,
    pub file: String,
    /// 1-based line of the marker (already shifted to the last line
    /// of the contiguous `//`-comment block containing the marker).
    pub line: usize,
    /// Which dimensions the marker tried to suppress. Empty only for a
    /// malformed marker surfaced via the invalid-marker side-channel (e.g.
    /// unclosed parens); a real parsed `Suppression` always carries at least
    /// one dimension, so this is non-empty for stale/too-loose orphans.
    pub dimensions: Vec<Dimension>,
    /// The marker's target, when it was a *targeted* `allow(dim, target[=N])`.
    /// Carried so reporters render which finding-kind is stale/too-loose
    /// (`qual:allow(srp, file_length=400)`), not just the dimension — vital
    /// when a file has several markers of the same dimension.
    pub target: Option<SuppressionTarget>,
    /// Optional human-readable rationale attached to the marker (for a
    /// too-loose pin, this carries the tighten-to-~value advice instead).
    pub reason: Option<String>,
    /// Why the marker is being reported (stale vs too-loose pin).
    pub kind: OrphanKind,
}

impl OrphanSuppression {
    /// The one-line message of the line-annotating formats (SARIF, GitHub):
    /// the marker, why it is reported and what to do. `all` names the
    /// dimensions of a marker without any.
    /// Operation: one match, the spec delegated.
    pub fn message(&self, all: &str) -> String {
        let dims: Vec<String> = self.dimensions.iter().map(|d| d.to_string()).collect();
        let dims = match dims.is_empty() {
            true => all.to_string(),
            false => dims.join(","),
        };
        let spec = self.marker_spec(&dims);
        let reason = self.reason.as_deref();
        match self.kind {
            OrphanKind::Stale => match reason {
                Some(r) => format!("Stale {spec} marker — no finding in window. Reason: {r}"),
                None => format!("Stale {spec} marker — no finding in window."),
            },
            OrphanKind::Duplicate => {
                format!(
                    "Duplicate {spec} marker — {}",
                    reason.unwrap_or("remove one")
                )
            }
            OrphanKind::PinTooLoose => format!(
                "Too-loose {spec} pin — {}",
                reason.unwrap_or("tighten the pin or remove it")
            ),
        }
    }

    /// The marker's target as a `qual:allow` argument — `"file_length=400"`
    /// for a metric pin, `"god_struct"` for a boolean target, `None` for a
    /// blanket/invalid marker. The structured form for JSON-style output.
    pub fn target_spec(&self) -> Option<String> {
        self.target.as_ref().map(|t| match t.pin() {
            Some(pin) => format!("{}={}", t.name(), fmt_pin(pin)),
            None => t.name().to_string(),
        })
    }

    /// The target rendered as a trailing argument for the `qual:allow(<dims>…)`
    /// spec — `""` for a blanket/invalid marker, `", file_length=400"` for a
    /// metric pin. Reporters append this to their dimension scope so a targeted
    /// orphan names its finding-kind.
    pub fn target_suffix(&self) -> String {
        self.target_spec()
            .map(|s| format!(", {s}"))
            .unwrap_or_default()
    }

    /// The marker as it is written in source, so every reporter names it the
    /// same way: `qual:allow(<scope>[, target])`, `qual:api`, or
    /// `qual:test_helper`. `allow_scope` is the caller's rendering of the
    /// dimension list — reporters differ in their empty-dimension wording, so
    /// that part stays with them while the marker naming lives here.
    /// Operation: match on the marker kind, no own calls.
    pub fn marker_spec(&self, allow_scope: &str) -> String {
        match self.marker {
            MarkerKind::Api => "qual:api".to_string(),
            MarkerKind::TestHelper => "qual:test_helper".to_string(),
            MarkerKind::AllowUnsafe => "qual:allow(unsafe)".to_string(),
            MarkerKind::Allow => {
                format!("qual:allow({allow_scope}{})", self.target_suffix())
            }
        }
    }
}

/// Render a pin without a trailing `.0` for whole numbers (mirrors the
/// orphan-detector's `fmt_num`).
fn fmt_pin(v: f64) -> String {
    if v.fract() == 0.0 {
        // `{:.0}` not `as i64`: a large finite pin (e.g. 1e30) would saturate
        // the cast to i64::MAX and misreport the target.
        format!("{v:.0}")
    } else {
        format!("{v}")
    }
}
