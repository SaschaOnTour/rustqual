//! DRY findings that stand in a group of places (duplicates, fragments,
//! repeated matches): one finding per place, each naming its function and
//! sharing the list of all places of the group.

use std::sync::Arc;

use super::FunctionNames;
use crate::adapters::analyzers::dry::fragments::{FragmentEntry, FragmentGroup};
use crate::adapters::analyzers::dry::functions::{DuplicateGroup, DuplicateKind};
use crate::adapters::analyzers::dry::match_patterns::RepeatedMatchGroup;
use crate::domain::findings::{
    DryFinding, DryFindingDetails, DryFindingKind, DuplicateParticipant, FragmentParticipant,
    GroupMember, RepeatedMatchParticipant,
};
use crate::domain::{Finding, FunctionPlace, Severity};

const SEV: Severity = Severity::Medium;

/// Group `id` of the duplicates.
pub(super) fn project_duplicate_group(
    (id, group): (usize, &DuplicateGroup),
    names: &FunctionNames,
) -> Vec<DryFinding> {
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
        .map(|(index, e)| {
            let function_at = FunctionPlace::new(&e.file, e.line, e.column);
            (index, e, function_at)
        })
        .map(|(index, e, function_at)| DuplicateParticipant {
            function_name: names.of(&function_at, &e.qualified_name),
            function_at,
            file: e.file.clone(),
            line: e.line,
            side: first_side.map(|n| if index < n { 1 } else { 2 }),
        })
        .collect();
    group
        .entries
        .iter()
        .enumerate()
        .map(|(index, e)| DryFinding {
            common: Finding {
                file: e.file.clone(),
                line: e.line,
                column: Some(e.column),
                rule_id: rule_id.into(),
                message: format!("duplicate of {} other function(s)", participants.len() - 1),
                severity: SEV,
                suppressed: group.suppressed,
            },
            kind,
            details: DryFindingDetails::Duplicate {
                participants: participants.clone(),
                member: GroupMember { id, index },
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

/// Group `id` of the fragments.
pub(super) fn project_fragment_group(
    (id, group): (usize, &FragmentGroup),
    names: &FunctionNames,
) -> Vec<DryFinding> {
    let markers = markers_by_entry(group);
    let participants: Arc<[FragmentParticipant]> = group
        .entries
        .iter()
        .zip(markers)
        .map(|(e, used_markers)| (e, used_markers, fragment_owner(e)))
        .map(|(e, used_markers, function_at)| FragmentParticipant {
            function_name: names.of(&function_at, &e.qualified_name),
            function_at,
            file: e.file.clone(),
            line: e.start_line,
            column: e.start_column,
            end_line: e.end_line,
            used_markers,
        })
        .collect();
    group
        .entries
        .iter()
        .enumerate()
        .map(|(index, e)| DryFinding {
            common: Finding {
                file: e.file.clone(),
                line: e.start_line,
                column: Some(e.start_column),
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
                member: GroupMember { id, index },
                statement_count: group.statement_count,
            },
        })
        .collect()
}

/// Where the name of the function a fragment stands in is.
/// Operation: struct construction, no own calls.
fn fragment_owner(e: &FragmentEntry) -> FunctionPlace {
    FunctionPlace::new(&e.file, e.function_at.0, e.function_at.1)
}

/// Group `id` of the repeated matches.
pub(super) fn project_repeated_match_group(
    (id, group): (usize, &RepeatedMatchGroup),
    names: &FunctionNames,
) -> Vec<DryFinding> {
    let owner_of = |e: &crate::adapters::analyzers::dry::match_patterns::RepeatedMatchEntry| {
        FunctionPlace::new(&e.file, e.function_at.0, e.function_at.1)
    };
    let participants: Arc<[RepeatedMatchParticipant]> = group
        .entries
        .iter()
        .map(|e| RepeatedMatchParticipant {
            function_name: names.of(&owner_of(e), &e.function_name),
            function_at: owner_of(e),
            file: e.file.clone(),
            line: e.line,
            arm_count: e.arm_count,
        })
        .collect();
    group
        .entries
        .iter()
        .enumerate()
        .map(|(index, e)| DryFinding {
            common: Finding {
                file: e.file.clone(),
                line: e.line,
                column: Some(e.column),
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
                member: GroupMember { id, index },
            },
        })
        .collect()
}
