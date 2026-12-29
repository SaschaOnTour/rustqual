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
    use crate::domain::findings::{DryFindingDetails, DryFindingKind};
    let mut seen: std::collections::HashSet<usize> = Default::default();
    analysis.findings.dry.iter().for_each(|f| {
        let Some((m, target)) = suppressible(f.kind) else {
            return;
        };
        // A duplicate stands at its function's name; the line of the others
        // is inside a body, where the column says nothing about the item.
        let at_name = matches!(
            f.kind,
            DryFindingKind::DuplicateExact | DryFindingKind::DuplicateSimilar
        );
        push(
            &f.common.file,
            FindingPosition {
                line: f.common.line,
                column: f.common.known_column().filter(|_| at_name),
                dim: Dimension::Dry,
                mode: m,
                target: Some(target),
                value: None,
            },
        );
        // Markers that excused a pair are in use, whichever place they sit
        // above; once per group, since its findings share the participants.
        if let DryFindingDetails::Fragment { participants, .. } = &f.details {
            if seen.insert(std::sync::Arc::as_ptr(participants) as *const () as usize) {
                for (file, position) in used_positions(participants, target) {
                    push(file, position);
                }
            }
        }
    });
}

/// One position per marker a group used.
/// Operation: flat map over the participants' markers.
fn used_positions<'a>(
    participants: &'a [crate::domain::findings::FragmentParticipant],
    target: &'static str,
) -> impl Iterator<Item = (&'a str, FindingPosition)> + 'a {
    participants.iter().flat_map(move |p| {
        p.used_markers.iter().map(move |&line| {
            let position = FindingPosition {
                line,
                column: None,
                dim: crate::findings::Dimension::Dry,
                mode: MatchMode::MarkerLine,
                target: Some(target),
                value: None,
            };
            (p.file.as_str(), position)
        })
    })
}

/// The match mode and target name `qual:allow(dry, …)` uses for a finding
/// kind, or `None` for the kinds it cannot silence (dead code: see above).
/// Wildcards use a tighter window: `mark_wildcard_suppressions` only accepts
/// the marker on the same line or immediately above.
/// Operation: kind dispatch.
fn suppressible(
    kind: crate::domain::findings::DryFindingKind,
) -> Option<(MatchMode, &'static str)> {
    use crate::domain::findings::DryFindingKind as K;
    let default = MatchMode::LineWindow(windows::DEFAULT);
    match kind {
        K::DuplicateExact | K::DuplicateSimilar => Some((default, "duplicate")),
        K::Fragment => Some((default, "fragment")),
        K::Boilerplate => Some((default, "boilerplate")),
        K::RepeatedMatch => Some((default, "repeated_matches")),
        K::Wildcard => Some((MatchMode::LineWindow(windows::WILDCARD), "wildcard_imports")),
        K::DeadCodeUncalled
        | K::DeadCodeTestOnly
        | K::DeadTypeUnused
        | K::DeadTypeTestOnly
        | K::FieldUnread
        | K::FieldTestOnly => None,
    }
}
