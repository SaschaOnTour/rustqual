//! DRY-dimension projection: 8 sub-categories (duplicate, fragment, dead-code,
//! dead-type, unread-field, wildcard, boilerplate, repeated-match) → typed `Vec<DryFinding>`.

use super::dry_groups::{
    project_duplicate_group, project_fragment_group, project_repeated_match_group,
};
use super::FunctionNames;
use crate::adapters::analyzers::dry::boilerplate::BoilerplateFind;
use crate::adapters::analyzers::dry::dead_code::{DeadCodeKind, DeadCodeWarning};
use crate::adapters::analyzers::dry::dead_types::{DeadTypeKind, DeadTypeWarning};
use crate::adapters::analyzers::dry::unread_fields::{UnreadFieldKind, UnreadFieldWarning};
use crate::adapters::analyzers::dry::wildcards::WildcardImportWarning;
use crate::app::secondary::SecondaryResults;
use crate::domain::findings::{DryFinding, DryFindingDetails, DryFindingKind};
use crate::domain::{Finding, FunctionPlace, Severity};

const SEV: Severity = Severity::Medium;

/// Project all DRY analyzer outputs into typed DryFinding entries.
///
/// The DRY sub-categories are flattened into a single Vec where the
/// variant lives in `details` and the rule-id discriminator lives in
/// `common.rule_id`. Each function is named as the analysis names it, found
/// by where its name stands.
pub(crate) fn project_dry(secondary: &SecondaryResults, names: &FunctionNames) -> Vec<DryFinding> {
    let mut out = Vec::new();
    out.extend(
        secondary
            .duplicates
            .iter()
            .enumerate()
            .flat_map(|g| project_duplicate_group(g, names)),
    );
    out.extend(
        secondary
            .fragments
            .iter()
            .enumerate()
            .flat_map(|g| project_fragment_group(g, names)),
    );
    out.extend(
        secondary
            .dead_code
            .iter()
            .map(|w| project_dead_code(w, names)),
    );
    out.extend(secondary.dead_types.iter().map(project_dead_type));
    out.extend(secondary.unread_fields.iter().map(project_unread_field));
    out.extend(
        secondary
            .wildcard_warnings
            .iter()
            .map(|w| project_wildcard(w, names)),
    );
    out.extend(
        secondary
            .boilerplate
            .iter()
            .map(|f| project_boilerplate(f, names)),
    );
    out.extend(
        secondary
            .repeated_matches
            .iter()
            .enumerate()
            .flat_map(|g| project_repeated_match_group(g, names)),
    );
    out
}

/// What every finding carries, for one no `qual:allow` can silence.
/// Operation: struct construction, no own calls.
fn common((file, line): (&str, usize), rule_id: &str, message: String) -> Finding {
    Finding {
        file: file.to_string(),
        line,
        column: None,
        rule_id: rule_id.into(),
        message,
        severity: SEV,
        suppressed: false,
    }
}

fn project_dead_code(warning: &DeadCodeWarning, names: &FunctionNames) -> DryFinding {
    let (rule_id, kind) = match warning.kind {
        DeadCodeKind::Uncalled => ("dry/dead_code/uncalled", DryFindingKind::DeadCodeUncalled),
        DeadCodeKind::TestOnly => ("dry/dead_code/testonly", DryFindingKind::DeadCodeTestOnly),
    };
    let owner = FunctionPlace::new(&warning.file, warning.line, warning.column);
    let qualified_name = names.of(&owner, &warning.qualified_name);
    DryFinding {
        common: Finding {
            column: Some(warning.column),
            ..common(
                (&warning.file, warning.line),
                rule_id,
                format!("dead code: {qualified_name} — {}", warning.suggestion),
            )
        },
        kind,
        details: DryFindingDetails::DeadCode {
            qualified_name,
            suggestion: Some(warning.suggestion.clone()),
            hint: warning.hint,
        },
    }
}

/// DRY-006 findings carry their own detail shape: they name a declaration
/// rather than a function, and the kind of declaration is part of the message.
fn project_dead_type(warning: &DeadTypeWarning) -> DryFinding {
    let rule = match warning.kind {
        DeadTypeKind::Unused => ("dry/dead_type/unused", DryFindingKind::DeadTypeUnused),
        DeadTypeKind::TestOnly => ("dry/dead_type/testonly", DryFindingKind::DeadTypeTestOnly),
    };
    let item = warning.item.label();
    let message = format!("dead {item}: {} — {}", warning.name, warning.suggestion);
    let at = (warning.file.as_str(), warning.line, warning.column);
    let what = (warning.name.as_str(), item);
    declaration_finding(at, rule, what, (&warning.suggestion, warning.hint), message)
}

/// DRY-007 shares the shape of DRY-006.
fn project_unread_field(warning: &UnreadFieldWarning) -> DryFinding {
    let rule = match warning.kind {
        UnreadFieldKind::Unread => ("dry/unread_field/unread", DryFindingKind::FieldUnread),
        UnreadFieldKind::TestOnly => ("dry/unread_field/testonly", DryFindingKind::FieldTestOnly),
    };
    let message = format!("unread field: {} — {}", warning.name, warning.suggestion);
    let at = (warning.file.as_str(), warning.line, warning.column);
    let what = (warning.name.as_str(), "field");
    declaration_finding(at, rule, what, (&warning.suggestion, warning.hint), message)
}

/// A finding about the declaration of `name`, an `item`, at `(file, line,
/// column)`.
/// Operation: struct construction, own call in a struct update.
fn declaration_finding(
    (file, line, column): (&str, usize, usize),
    (rule_id, kind): (&str, DryFindingKind),
    (name, item): (&str, &'static str),
    (suggestion, hint): (&str, &'static str),
    message: String,
) -> DryFinding {
    DryFinding {
        common: Finding {
            column: Some(column),
            ..common((file, line), rule_id, message)
        },
        kind,
        details: DryFindingDetails::DeadType {
            name: name.to_string(),
            item,
            suggestion: suggestion.to_string(),
            hint,
        },
    }
}

fn project_wildcard(warning: &WildcardImportWarning, names: &FunctionNames) -> DryFinding {
    let owner = warning
        .function_at
        .map(|(line, column)| FunctionPlace::new(&warning.file, line, column));
    let function = owner.as_ref().and_then(|at| names.find(at));
    let message = match &function {
        Some(name) => format!("wildcard import: {} in {name}", warning.module_path),
        None => format!("wildcard import: {}", warning.module_path),
    };
    DryFinding {
        common: Finding {
            file: warning.file.clone(),
            line: warning.line,
            column: Some(warning.column),
            rule_id: "dry/wildcard".into(),
            message,
            severity: SEV,
            suppressed: warning.suppressed,
        },
        kind: DryFindingKind::Wildcard,
        details: DryFindingDetails::Wildcard {
            module_path: warning.module_path.clone(),
            function,
            function_at: owner,
        },
    }
}

fn project_boilerplate(find: &BoilerplateFind, names: &FunctionNames) -> DryFinding {
    let owner = find
        .function_column
        .map(|column| FunctionPlace::new(&find.file, find.line, column));
    let function = owner.as_ref().and_then(|at| names.find(at));
    let message = match &function {
        Some(name) => format!("{name}: {}", find.description),
        None => find.description.clone(),
    };
    DryFinding {
        common: Finding {
            file: find.file.clone(),
            line: find.line,
            column: find.function_column,
            rule_id: format!("dry/boilerplate/{}", find.pattern_id),
            message,
            severity: SEV,
            suppressed: find.suppressed,
        },
        kind: DryFindingKind::Boilerplate,
        details: DryFindingDetails::Boilerplate {
            pattern_id: find.pattern_id.clone(),
            struct_name: find.struct_name.clone(),
            suggestion: find.suggestion.clone(),
            function,
        },
    }
}
