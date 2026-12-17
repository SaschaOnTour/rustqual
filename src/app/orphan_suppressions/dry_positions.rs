//! Positions of DRY findings for orphan matching.

use super::positions::{FindingPosition, MatchMode};
use crate::app::suppression_windows as windows;

/// Positions for DRY findings (duplicates, dead code, fragments,
/// boilerplate, wildcards, repeated matches).
/// Operation: iterates DRY finding arrays pushing each entry.
pub(super) fn collect_dry_positions<F>(
    analysis: &crate::report::AnalysisResult,
    config: &crate::config::Config,
    push: &mut F,
) where
    F: FnMut(&str, FindingPosition),
{
    use crate::findings::Dimension;
    // DRY findings come from two top-level config toggles:
    // `duplicates.enabled` (DRY-001 duplicates, DRY-002 dead code,
    // DRY-003 fragments, DRY-004 wildcard imports, DRY-005 repeated
    // match patterns) and `boilerplate.enabled` (BP-001..BP-010
    // pattern family). If both are off, suppressing DRY is a no-op
    // and any qual:allow(dry) marker SHOULD surface as orphan.
    if !config.duplicates.enabled && !config.boilerplate.enabled {
        return;
    }
    // Default DRY window (duplicates, fragments, boilerplate,
    // repeated matches). Dead-code findings are intentionally *not*
    // included: they are not suppressible via `qual:allow(dry)` —
    // exclusions happen via `qual:api`, `qual:test_helper`,
    // `#[allow(dead_code)]`, or being a test function, all handled
    // at the declaration-collection layer. Including them here
    // would let an unrelated `qual:allow(dry)` marker falsely mask
    // a stale suppression as non-orphan.
    use crate::domain::findings::DryFindingKind;
    let mode = MatchMode::LineWindow(windows::DEFAULT);
    // Wildcards use a tighter window: `mark_wildcard_suppressions`
    // only accepts the marker on the same line or immediately above.
    let wildcard_mode = MatchMode::LineWindow(windows::WILDCARD);
    analysis.findings.dry.iter().for_each(|f| {
        let (m, target) = match f.kind {
            DryFindingKind::DuplicateExact | DryFindingKind::DuplicateSimilar => {
                (mode, "duplicate")
            }
            DryFindingKind::Fragment => (mode, "fragment"),
            DryFindingKind::Boilerplate => (mode, "boilerplate"),
            DryFindingKind::RepeatedMatch => (mode, "repeated_matches"),
            DryFindingKind::Wildcard => (wildcard_mode, "wildcard_imports"),
            // Dead-code findings are intentionally *not* included: they are
            // not suppressible via `qual:allow(dry)` (see comment above).
            DryFindingKind::DeadCodeUncalled
            | DryFindingKind::DeadCodeTestOnly
            | DryFindingKind::DeadTypeUnused
            | DryFindingKind::DeadTypeTestOnly => return,
        };
        // A fragment kept alive by an overlapping later start is silenced by
        // a marker there as much as by one at its first start.
        let later = other_starts_of(f);
        for line in std::iter::once(f.common.line).chain(later) {
            push(
                &f.common.file,
                FindingPosition {
                    line,
                    dim: Dimension::Dry,
                    mode: m,
                    target: Some(target),
                    value: None,
                },
            );
        }
    });
}

/// The other starts of the place this finding sits on.
/// Operation: participant lookup, no own calls.
fn other_starts_of(f: &crate::domain::findings::DryFinding) -> Vec<usize> {
    use crate::domain::findings::DryFindingDetails;
    match &f.details {
        DryFindingDetails::Fragment { participants, .. } => participants
            .iter()
            .find(|p| p.file == f.common.file && p.line == f.common.line)
            .map_or_else(Vec::new, |p| p.other_starts.clone()),
        _ => Vec::new(),
    }
}
