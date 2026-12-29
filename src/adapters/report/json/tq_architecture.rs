//! JSON section builders for test quality and architecture.

use super::super::json_types::{JsonArchitectureFinding, JsonTqWarning};
use crate::domain::findings::{ArchitectureFinding, TqFinding};

pub(super) fn build_tq(findings: &[TqFinding]) -> Vec<JsonTqWarning> {
    findings
        .iter()
        .map(|f| JsonTqWarning {
            file: f.common.file.clone(),
            line: f.common.line,
            column: f.common.shown_column(),
            function_name: f.function_name.clone(),
            kind: f.kind.meta().json_kind.to_string(),
            coverage: f.coverage.json().to_string(),
            suppressed: f.common.suppressed,
        })
        .collect()
}

pub(super) fn build_architecture(findings: &[ArchitectureFinding]) -> Vec<JsonArchitectureFinding> {
    findings
        .iter()
        .map(|f| JsonArchitectureFinding {
            file: f.common.file.clone(),
            line: f.common.line,
            rule_id: f.common.rule_id.clone(),
            severity: f.common.severity.levels().lowercase.to_string(),
            message: f.common.message.clone(),
            suppressed: f.common.suppressed,
        })
        .collect()
}
