//! DRY-dimension projection: 8 sub-categories (duplicate, fragment, dead-code,
//! dead-type, unread-field, wildcard, boilerplate, repeated-match) → typed `Vec<DryFinding>`.

use std::sync::Arc;

use crate::adapters::analyzers::dry::boilerplate::BoilerplateFind;
use crate::adapters::analyzers::dry::dead_code::{DeadCodeKind, DeadCodeWarning};
use crate::adapters::analyzers::dry::dead_types::{DeadTypeKind, DeadTypeWarning};
use crate::adapters::analyzers::dry::fragments::FragmentGroup;
use crate::adapters::analyzers::dry::functions::{DuplicateGroup, DuplicateKind};
use crate::adapters::analyzers::dry::match_patterns::RepeatedMatchGroup;
use crate::adapters::analyzers::dry::unread_fields::{UnreadFieldKind, UnreadFieldWarning};
use crate::adapters::analyzers::dry::wildcards::WildcardImportWarning;
use crate::app::secondary::SecondaryResults;
use crate::domain::findings::{
    DryFinding, DryFindingDetails, DryFindingKind, DuplicateParticipant, FragmentParticipant,
    RepeatedMatchParticipant,
};
use crate::domain::{Finding, Severity};

const SEV: Severity = Severity::Medium;

/// Project all DRY analyzer outputs into typed DryFinding entries.
///
/// The DRY sub-categories are flattened into a single Vec where the
/// variant lives in `details` and the rule-id discriminator lives in
/// `common.rule_id`.
pub(crate) fn project_dry(secondary: &SecondaryResults) -> Vec<DryFinding> {
    let mut out = Vec::new();
    out.extend(
        secondary
            .duplicates
            .iter()
            .flat_map(project_duplicate_group),
    );
    out.extend(secondary.fragments.iter().flat_map(project_fragment_group));
    out.extend(secondary.dead_code.iter().map(project_dead_code));
    out.extend(secondary.dead_types.iter().map(project_dead_type));
    out.extend(secondary.unread_fields.iter().map(project_unread_field));
    out.extend(secondary.wildcard_warnings.iter().map(project_wildcard));
    out.extend(secondary.boilerplate.iter().map(project_boilerplate));
    out.extend(
        secondary
            .repeated_matches
            .iter()
            .flat_map(project_repeated_match_group),
    );
    out
}

fn project_duplicate_group(group: &DuplicateGroup) -> Vec<DryFinding> {
    let (rule_id, kind, similarity, first_side) = match &group.kind {
        DuplicateKind::Exact => (
            "dry/duplicate/exact",
            DryFindingKind::DuplicateExact,
            None,
            None,
        ),
        DuplicateKind::NearDuplicate {
            similarity,
            first_side,
        } => (
            "dry/duplicate/similar",
            DryFindingKind::DuplicateSimilar,
            Some(*similarity),
            Some(*first_side),
        ),
    };
    // Shared by every finding of the group: a copy per finding grows with the
    // square of the group size.
    let participants: Arc<[DuplicateParticipant]> = group
        .entries
        .iter()
        .enumerate()
        .map(|(index, e)| DuplicateParticipant {
            function_name: e.qualified_name.clone(),
            file: e.file.clone(),
            line: e.line,
            side: first_side.map(|n| if index < n { 1 } else { 2 }),
        })
        .collect();
    group
        .entries
        .iter()
        .map(|e| DryFinding {
            common: Finding {
                file: e.file.clone(),
                line: e.line,
                column: 0,
                rule_id: rule_id.into(),
                message: format!("duplicate of {} other function(s)", participants.len() - 1),
                severity: SEV,
                suppressed: group.suppressed,
            },
            kind,
            details: DryFindingDetails::Duplicate {
                participants: participants.clone(),
                similarity,
            },
        })
        .collect()
}

/// The used markers of each entry's file, each handed to one entry only.
/// Operation: dedup by `(file, line)` over the entries.
fn markers_by_entry(group: &FragmentGroup) -> Vec<Vec<usize>> {
    let mut taken: std::collections::HashSet<&(String, usize)> = Default::default();
    group
        .entries
        .iter()
        .map(|e| {
            group
                .used_markers
                .iter()
                .filter(|m| m.0 == e.file && taken.insert(m))
                .map(|m| m.1)
                .collect()
        })
        .collect()
}

fn project_fragment_group(group: &FragmentGroup) -> Vec<DryFinding> {
    let markers = markers_by_entry(group);
    let participants: Arc<[FragmentParticipant]> = group
        .entries
        .iter()
        .zip(markers)
        .map(|(e, used_markers)| FragmentParticipant {
            function_name: e.qualified_name.clone(),
            file: e.file.clone(),
            line: e.start_line,
            end_line: e.end_line,
            used_markers,
        })
        .collect();
    group
        .entries
        .iter()
        .map(|e| DryFinding {
            common: Finding {
                file: e.file.clone(),
                line: e.start_line,
                column: 0,
                rule_id: "dry/fragment".into(),
                message: format!(
                    "duplicate {}-statement fragment shared with {} other location(s)",
                    group.statement_count,
                    participants.len() - 1
                ),
                severity: SEV,
                suppressed: group.suppressed,
            },
            kind: DryFindingKind::Fragment,
            details: DryFindingDetails::Fragment {
                participants: participants.clone(),
                statement_count: group.statement_count,
            },
        })
        .collect()
}

/// What every finding carries, for one no `qual:allow` can silence.
/// Operation: struct construction, no own calls.
fn common((file, line): (&str, usize), rule_id: &str, message: String) -> Finding {
    Finding {
        file: file.to_string(),
        line,
        column: 0,
        rule_id: rule_id.into(),
        message,
        severity: SEV,
        suppressed: false,
    }
}

fn project_dead_code(warning: &DeadCodeWarning) -> DryFinding {
    let (rule_id, kind) = match warning.kind {
        DeadCodeKind::Uncalled => ("dry/dead_code/uncalled", DryFindingKind::DeadCodeUncalled),
        DeadCodeKind::TestOnly => ("dry/dead_code/testonly", DryFindingKind::DeadCodeTestOnly),
    };
    DryFinding {
        common: common(
            (&warning.file, warning.line),
            rule_id,
            format!(
                "dead code: {} — {}",
                warning.qualified_name, warning.suggestion
            ),
        ),
        kind,
        details: DryFindingDetails::DeadCode {
            qualified_name: warning.qualified_name.clone(),
            suggestion: Some(warning.suggestion.clone()),
            hint: warning.hint,
        },
    }
}

/// DRY-006 findings carry their own detail shape: they name a declaration
/// rather than a function, and the kind of declaration is part of the message.
fn project_dead_type(warning: &DeadTypeWarning) -> DryFinding {
    let (rule_id, kind) = match warning.kind {
        DeadTypeKind::Unused => ("dry/dead_type/unused", DryFindingKind::DeadTypeUnused),
        DeadTypeKind::TestOnly => ("dry/dead_type/testonly", DryFindingKind::DeadTypeTestOnly),
    };
    let item = warning.item.label();
    let message = format!("dead {item}: {} — {}", warning.name, warning.suggestion);
    DryFinding {
        common: common((&warning.file, warning.line), rule_id, message),
        kind,
        details: DryFindingDetails::DeadType {
            name: warning.name.clone(),
            item,
            suggestion: warning.suggestion.clone(),
            hint: warning.hint,
        },
    }
}

/// DRY-007 shares the shape of DRY-006.
fn project_unread_field(warning: &UnreadFieldWarning) -> DryFinding {
    let (rule_id, kind) = match warning.kind {
        UnreadFieldKind::Unread => ("dry/unread_field/unread", DryFindingKind::FieldUnread),
        UnreadFieldKind::TestOnly => ("dry/unread_field/testonly", DryFindingKind::FieldTestOnly),
    };
    let message = format!("unread field: {} — {}", warning.name, warning.suggestion);
    DryFinding {
        common: common((&warning.file, warning.line), rule_id, message),
        kind,
        details: DryFindingDetails::DeadType {
            name: warning.name.clone(),
            item: "field",
            suggestion: warning.suggestion.clone(),
            hint: warning.hint,
        },
    }
}

fn project_wildcard(warning: &WildcardImportWarning) -> DryFinding {
    DryFinding {
        common: Finding {
            file: warning.file.clone(),
            line: warning.line,
            column: 0,
            rule_id: "dry/wildcard".into(),
            message: format!("wildcard import: {}", warning.module_path),
            severity: SEV,
            suppressed: warning.suppressed,
        },
        kind: DryFindingKind::Wildcard,
        details: DryFindingDetails::Wildcard {
            module_path: warning.module_path.clone(),
        },
    }
}

fn project_boilerplate(find: &BoilerplateFind) -> DryFinding {
    DryFinding {
        common: Finding {
            file: find.file.clone(),
            line: find.line,
            column: 0,
            rule_id: format!("dry/boilerplate/{}", find.pattern_id),
            message: find.description.clone(),
            severity: SEV,
            suppressed: find.suppressed,
        },
        kind: DryFindingKind::Boilerplate,
        details: DryFindingDetails::Boilerplate {
            pattern_id: find.pattern_id.clone(),
            struct_name: find.struct_name.clone(),
            suggestion: find.suggestion.clone(),
        },
    }
}

fn project_repeated_match_group(group: &RepeatedMatchGroup) -> Vec<DryFinding> {
    let participants: Vec<RepeatedMatchParticipant> = group
        .entries
        .iter()
        .map(|e| RepeatedMatchParticipant {
            function_name: e.function_name.clone(),
            file: e.file.clone(),
            line: e.line,
            arm_count: e.arm_count,
        })
        .collect();
    group
        .entries
        .iter()
        .map(|e| DryFinding {
            common: Finding {
                file: e.file.clone(),
                line: e.line,
                column: 0,
                rule_id: "dry/repeated_match".into(),
                message: format!(
                    "repeated match on {} ({} occurrences)",
                    group.enum_name,
                    group.entries.len()
                ),
                severity: SEV,
                suppressed: group.suppressed,
            },
            kind: DryFindingKind::RepeatedMatch,
            details: DryFindingDetails::RepeatedMatch {
                enum_name: group.enum_name.clone(),
                participants: participants.clone(),
            },
        })
        .collect()
}
