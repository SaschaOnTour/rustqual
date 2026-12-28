//! The stale-marker list of the JSON output.

use super::super::json_types::JsonOrphanSuppression;

pub(super) fn build_orphans(
    suppressions: &[crate::domain::findings::OrphanSuppression],
) -> Vec<JsonOrphanSuppression> {
    suppressions
        .iter()
        .map(|w| JsonOrphanSuppression {
            marker: w.marker.json_kind(),
            file: w.file.clone(),
            line: w.line,
            kind: w.kind.json_kind(),
            dimensions: w.dimensions.iter().map(|d| format!("{d}")).collect(),
            target: w.target_spec(),
            reason: w.reason.clone(),
        })
        .collect()
}
