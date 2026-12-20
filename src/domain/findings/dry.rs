//! Typed Finding for the DRY dimension.
//!
//! DRY is the most heterogeneous dimension: it produces seven distinct
//! finding shapes (Duplicate, Fragment, DeadCode, DeadType, Wildcard,
//! Boilerplate, RepeatedMatch). Each variant of `DryFindingDetails` carries its
//! own per-finding data; the wrapping `DryFinding` keeps a uniform surface for
//! collection and rendering.

use crate::domain::Finding;

/// Sub-category of DRY finding. Mirrors the rule-id last segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DryFindingKind {
    DuplicateExact,
    DuplicateSimilar,
    Fragment,
    DeadCodeUncalled,
    DeadCodeTestOnly,
    /// DRY-006: a type or constant nothing refers to.
    DeadTypeUnused,
    /// DRY-006: a type or constant only test code refers to.
    DeadTypeTestOnly,
    /// DRY-007: a field nothing reads.
    FieldUnread,
    /// DRY-007: a field only test code reads.
    FieldTestOnly,
    Wildcard,
    Boilerplate,
    RepeatedMatch,
}

/// Per-kind static labels used by reporters. Centralised so the
/// kind→string mapping happens in one place — adding a new kind
/// variant is a single-match update.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DryKindMeta {
    /// HTML kind label (e.g. `"Exact"`, `"Similar"`).
    pub html_kind_label: &'static str,
    /// HTML dead-code tag (e.g. `"uncalled"`, `"test-only"`); empty
    /// for non-dead-code variants.
    pub html_dead_code_tag: &'static str,
    /// JSON kind label (e.g. `"exact"`, `"near_duplicate"`,
    /// `"uncalled"`, `"test_only"`).
    pub json_label: &'static str,
}

impl DryFindingKind {
    /// Static metadata for this kind: HTML labels, JSON labels.
    pub const fn meta(self) -> DryKindMeta {
        let (html, dead_tag, json) = match self {
            Self::DuplicateExact => ("Exact", "", "exact"),
            Self::DuplicateSimilar => ("Similar", "", "near_duplicate"),
            Self::Fragment => ("Fragment", "", "fragment"),
            Self::DeadCodeUncalled => ("Dead", "uncalled", "uncalled"),
            Self::DeadCodeTestOnly => ("Dead", "test-only", "test_only"),
            Self::DeadTypeUnused => ("Dead", "unused type", "unused_type"),
            Self::DeadTypeTestOnly => ("Dead", "type test-only", "test_only_type"),
            Self::FieldUnread => ("Dead", "unread field", "unread_field"),
            Self::FieldTestOnly => ("Dead", "field test-only", "test_only_field"),
            Self::Wildcard => ("Wildcard", "", "wildcard"),
            Self::Boilerplate => ("Boilerplate", "", "boilerplate"),
            Self::RepeatedMatch => ("Repeated", "", "repeated_match"),
        };
        DryKindMeta {
            html_kind_label: html,
            html_dead_code_tag: dead_tag,
            json_label: json,
        }
    }
}

/// One participant in a duplicate-function group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateParticipant {
    pub function_name: String,
    pub file: String,
    pub line: usize,
    /// Which side of a near-duplicate finding this function is on (1 or 2);
    /// functions on the same side are exact copies of each other. `None` in
    /// an exact group.
    pub side: Option<u8>,
}

/// One participant in a fragment group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FragmentParticipant {
    pub function_name: String,
    pub file: String,
    pub line: usize,
    pub end_line: usize,
    /// Lines of the markers in this file that excused a pair of the group:
    /// they are in use, whichever place they sit above.
    pub used_markers: Vec<usize>,
}

/// One participant in a repeated-match group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepeatedMatchParticipant {
    pub function_name: String,
    pub file: String,
    pub line: usize,
    /// Number of arms in this occurrence's match expression.
    pub arm_count: usize,
}

/// Per-variant detail for a DRY finding.
#[derive(Debug, Clone, PartialEq)]
pub enum DryFindingDetails {
    Duplicate {
        participants: std::sync::Arc<[DuplicateParticipant]>,
        /// Similarity score for near-duplicate groups (0.0..=1.0).
        /// `None` for exact duplicates — they don't need a score.
        similarity: Option<f64>,
    },
    Fragment {
        participants: std::sync::Arc<[FragmentParticipant]>,
        statement_count: usize,
    },
    DeadCode {
        qualified_name: String,
        suggestion: Option<String>,
        /// The part of `suggestion` even a one-line output shows: what to check
        /// before removing it. Empty if nothing.
        hint: &'static str,
    },
    /// DRY-006 and DRY-007. A separate shape from `DeadCode`: it names a declaration, not a
    /// function, and carries what kind of declaration it was.
    DeadType {
        name: String,
        /// `struct`, `enum`, `union`, `type alias`, `const`, `static` or `field`.
        item: &'static str,
        suggestion: String,
        /// As for `DeadCode`.
        hint: &'static str,
    },
    Wildcard {
        module_path: String,
    },
    Boilerplate {
        pattern_id: String,
        struct_name: Option<String>,
        suggestion: String,
    },
    RepeatedMatch {
        enum_name: String,
        participants: Vec<RepeatedMatchParticipant>,
    },
}

/// DRY finding — duplicate code, dead code, wildcard import, etc.
#[derive(Debug, Clone, PartialEq)]
pub struct DryFinding {
    /// Common metadata.
    pub common: Finding,
    /// Which DRY sub-category triggered.
    pub kind: DryFindingKind,
    /// Per-variant detail.
    pub details: DryFindingDetails,
}

impl DryFinding {
    /// The function of the participant this finding is reported at. A group
    /// finding sits at a participant's own place, which for a fragment lies
    /// inside a body, so a lookup by function start line cannot find it.
    /// Operation: search over the participants.
    pub fn participant_name(&self) -> Option<&str> {
        let at = |file: &str, line: usize| file == self.common.file && line == self.common.line;
        match &self.details {
            DryFindingDetails::Duplicate { participants, .. } => participants
                .iter()
                .find(|p| at(&p.file, p.line))
                .map(|p| p.function_name.as_str()),
            DryFindingDetails::Fragment { participants, .. } => participants
                .iter()
                .find(|p| at(&p.file, p.line))
                .map(|p| p.function_name.as_str()),
            _ => None,
        }
    }
}
