//! JSON DRY-section builders: duplicates, dead_code, fragments,
//! wildcards, boilerplate, repeated_matches. Each typed `DryFinding`
//! variant projects to its corresponding JSON section type.

use std::collections::HashSet;

use super::super::json_types::{
    JsonBoilerplateFind, JsonDeadCodeWarning, JsonDeadTypeWarning, JsonDuplicateEntry,
    JsonDuplicateGroup, JsonFragmentEntry, JsonFragmentGroup, JsonRepeatedMatchEntry,
    JsonRepeatedMatchGroup, JsonWildcardWarning,
};
use crate::adapters::report::projections::dry::{boilerplate_rows, wildcard_rows};
use crate::domain::findings::{DryFinding, DryFindingDetails, DryFindingKind};

pub(super) fn build_duplicates(findings: &[DryFinding]) -> Vec<JsonDuplicateGroup> {
    let mut seen = HashSet::new();
    let mut groups = Vec::new();
    findings
        .iter()
        .filter(|f| !f.common.suppressed)
        .for_each(|f| {
            if let DryFindingDetails::Duplicate {
                participants,
                similarity,
                ..
            } = &f.details
            {
                if !seen.insert(f.group_id()) {
                    return;
                }
                groups.push(JsonDuplicateGroup {
                    kind: f.kind.meta().json_label.to_string(),
                    similarity: *similarity,
                    entries: participants
                        .iter()
                        .map(|p| JsonDuplicateEntry {
                            name: p.function_name.clone(),
                            qualified_name: p.function_name.clone(),
                            file: p.file.clone(),
                            line: p.line,
                            column: p.function_at.column + 1,
                            side: p.side,
                        })
                        .collect(),
                });
            }
        });
    groups
}

pub(super) fn build_dead_code(findings: &[DryFinding]) -> Vec<JsonDeadCodeWarning> {
    findings
        .iter()
        .filter(|f| !f.common.suppressed)
        .filter_map(|f| match (&f.kind, &f.details) {
            (
                DryFindingKind::DeadCodeUncalled | DryFindingKind::DeadCodeTestOnly,
                DryFindingDetails::DeadCode {
                    qualified_name,
                    suggestion,
                    ..
                },
            ) => Some(JsonDeadCodeWarning {
                function_name: qualified_name.clone(),
                qualified_name: qualified_name.clone(),
                file: f.common.file.clone(),
                line: f.common.line,
                column: f.common.shown_column(),
                kind: f.kind.meta().json_label.to_string(),
                suggestion: suggestion.clone().unwrap_or_default(),
            }),
            _ => None,
        })
        .collect()
}

pub(super) fn build_dead_types(findings: &[DryFinding]) -> Vec<JsonDeadTypeWarning> {
    findings
        .iter()
        .filter(|f| !f.common.suppressed)
        .filter_map(|f| match &f.details {
            DryFindingDetails::DeadType {
                name,
                item,
                suggestion,
                ..
            } => Some(JsonDeadTypeWarning {
                name: name.clone(),
                item: (*item).to_string(),
                file: f.common.file.clone(),
                line: f.common.line,
                column: f.common.shown_column(),
                kind: f.kind.meta().json_label.to_string(),
                suggestion: suggestion.clone(),
            }),
            _ => None,
        })
        .collect()
}

pub(super) fn build_fragments(findings: &[DryFinding]) -> Vec<JsonFragmentGroup> {
    let mut seen = HashSet::new();
    let mut groups = Vec::new();
    findings
        .iter()
        .filter(|f| !f.common.suppressed)
        .for_each(|f| {
            if let DryFindingDetails::Fragment {
                participants,
                statement_count,
                ..
            } = &f.details
            {
                if !seen.insert(f.group_id()) {
                    return;
                }
                groups.push(JsonFragmentGroup {
                    statement_count: *statement_count,
                    entries: participants
                        .iter()
                        .map(|p| JsonFragmentEntry {
                            function_name: p.function_name.clone(),
                            qualified_name: p.function_name.clone(),
                            file: p.file.clone(),
                            start_line: p.line,
                            end_line: p.end_line,
                            function_line: p.function_at.line,
                            function_column: p.function_at.column + 1,
                        })
                        .collect(),
                });
            }
        });
    groups
}

pub(super) fn build_wildcards(findings: &[DryFinding]) -> Vec<JsonWildcardWarning> {
    wildcard_rows(findings)
        .into_iter()
        .map(|r| {
            let at = r.function.as_ref().map(|(_, at)| (at.line, at.column + 1));
            JsonWildcardWarning {
                file: r.file,
                line: r.line,
                column: r.column,
                module_path: r.module_path,
                function_line: at.map(|a| a.0),
                function_column: at.map(|a| a.1),
                function: r.function.map(|(name, _)| name),
            }
        })
        .collect()
}

pub(super) fn build_boilerplate(findings: &[DryFinding]) -> Vec<JsonBoilerplateFind> {
    boilerplate_rows(findings)
        .into_iter()
        .map(|r| JsonBoilerplateFind {
            pattern_id: r.pattern_id,
            file: r.file,
            line: r.line,
            column: r.column,
            struct_name: r.struct_name,
            function: r.function,
            description: r.message,
            suggestion: r.suggestion,
        })
        .collect()
}

pub(super) fn build_repeated_matches(findings: &[DryFinding]) -> Vec<JsonRepeatedMatchGroup> {
    // Dedup key: enum_name + sorted participant places (`group_key`).
    // Keying on enum_name alone collapses two distinct repeated patterns
    // over the same enum into one group.
    let mut seen = HashSet::new();
    let mut groups = Vec::new();
    findings
        .iter()
        .filter(|f| !f.common.suppressed)
        .for_each(|f| {
            if let DryFindingDetails::RepeatedMatch {
                enum_name,
                participants,
                ..
            } = &f.details
            {
                if !seen.insert(f.group_id()) {
                    return;
                }
                groups.push(JsonRepeatedMatchGroup {
                    enum_name: enum_name.clone(),
                    entries: participants
                        .iter()
                        .map(|p| JsonRepeatedMatchEntry {
                            file: p.file.clone(),
                            line: p.line,
                            function_name: p.function_name.clone(),
                            function_line: p.function_at.line,
                            function_column: p.function_at.column + 1,
                            arm_count: p.arm_count,
                        })
                        .collect(),
                });
            }
        });
    groups
}
