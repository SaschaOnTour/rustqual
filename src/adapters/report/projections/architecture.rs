//! Shared Architecture projection: the unsuppressed findings as flat rows.

use crate::domain::findings::ArchitectureFinding;

/// Atomic architecture row, shared by the text and HTML reporters.
pub(crate) struct ArchitectureRow {
    pub file: String,
    pub line: usize,
    pub rule_id: String,
    pub message: String,
}

pub(crate) fn architecture_rows(findings: &[ArchitectureFinding]) -> Vec<ArchitectureRow> {
    findings
        .iter()
        .filter(|f| !f.common.suppressed)
        .map(|f| ArchitectureRow {
            file: f.common.file.clone(),
            line: f.common.line,
            rule_id: f.common.rule_id.clone(),
            message: f.common.message.clone(),
        })
        .collect()
}
