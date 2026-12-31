//! Per-dimension category-and-detail mappings used by the
//! findings-list reporter. Pure projections from typed Findings into
//! the (category, detail) pair that one-line-per-finding output expects.

use crate::domain::findings::{
    ComplexityFinding, ComplexityFindingKind, CouplingFinding, CouplingFindingDetails, DryFinding,
    DryFindingDetails, DryFindingKind, SrpFinding, SrpFindingDetails, SrpFindingKind,
    TqFindingKind,
};

pub(super) fn complexity_category(kind: ComplexityFindingKind) -> &'static str {
    match kind {
        ComplexityFindingKind::Cognitive => "COGNITIVE",
        ComplexityFindingKind::Cyclomatic => "CYCLOMATIC",
        ComplexityFindingKind::NestingDepth => "NESTING",
        ComplexityFindingKind::FunctionLength => "LONG_FN",
        ComplexityFindingKind::MagicNumber => "MAGIC_NUMBER",
        ComplexityFindingKind::Unsafe => "UNSAFE",
        ComplexityFindingKind::ErrorHandling => "ERROR_HANDLING",
    }
}

pub(super) fn complexity_detail(f: &ComplexityFinding) -> String {
    match f.kind {
        ComplexityFindingKind::Cognitive => format!("cognitive {}", f.metric_value),
        ComplexityFindingKind::Cyclomatic => format!("cyclomatic {}", f.metric_value),
        ComplexityFindingKind::NestingDepth => format!("depth {}", f.metric_value),
        ComplexityFindingKind::FunctionLength => format!("{} lines", f.metric_value),
        ComplexityFindingKind::MagicNumber => f
            .common
            .message
            .split_whitespace()
            .nth(2)
            .unwrap_or(&f.common.message)
            .to_string(),
        ComplexityFindingKind::Unsafe => format!("{} blocks", f.metric_value),
        ComplexityFindingKind::ErrorHandling => match f.metric_value {
            1 => "1 call".into(),
            n => format!("{n} calls"),
        },
    }
}

pub(super) fn dry_category_detail(f: &DryFinding) -> (&'static str, String) {
    match (f.kind, &f.details) {
        (DryFindingKind::DuplicateExact, DryFindingDetails::Duplicate { .. }) => {
            ("DUPLICATE", "exact".into())
        }
        (DryFindingKind::DuplicateSimilar, DryFindingDetails::Duplicate { .. }) => {
            ("DUPLICATE", "similar".into())
        }
        (
            DryFindingKind::Fragment,
            DryFindingDetails::Fragment {
                statement_count, ..
            },
        ) => ("FRAGMENT", format!("{statement_count} stmts")),
        (
            DryFindingKind::DeadCodeUncalled,
            DryFindingDetails::DeadCode {
                qualified_name,
                hint,
                ..
            },
        ) => ("DEAD_CODE", format!("{qualified_name}{hint}")),
        (
            DryFindingKind::DeadCodeTestOnly,
            DryFindingDetails::DeadCode {
                qualified_name,
                hint,
                ..
            },
        ) => ("DEAD_CODE", format!("testonly {qualified_name}{hint}")),
        (
            DryFindingKind::DeadTypeUnused,
            DryFindingDetails::DeadType {
                name, item, hint, ..
            },
        ) => ("DEAD_TYPE", format!("{item} {name}{hint}")),
        (
            DryFindingKind::DeadTypeTestOnly,
            DryFindingDetails::DeadType {
                name, item, hint, ..
            },
        ) => ("DEAD_TYPE", format!("testonly {item} {name}{hint}")),
        (DryFindingKind::FieldUnread, DryFindingDetails::DeadType { name, hint, .. }) => {
            ("UNREAD_FIELD", format!("{name}{hint}"))
        }
        (DryFindingKind::FieldTestOnly, DryFindingDetails::DeadType { name, hint, .. }) => {
            ("UNREAD_FIELD", format!("testonly {name}{hint}"))
        }
        (DryFindingKind::Wildcard, DryFindingDetails::Wildcard { module_path, .. }) => {
            ("WILDCARD", module_path.clone())
        }
        (DryFindingKind::Boilerplate, DryFindingDetails::Boilerplate { pattern_id, .. }) => {
            ("BOILERPLATE", boilerplate_detail(pattern_id))
        }
        (DryFindingKind::RepeatedMatch, DryFindingDetails::RepeatedMatch { enum_name, .. }) => {
            ("REPEATED_MATCH", enum_name.clone())
        }
        _ => ("UNKNOWN", f.common.message.clone()),
    }
}

/// `BP-009 Struct update boilerplate` — id plus registry title. The compact
/// summary line is often the only view a consumer sees (agents tail the
/// output), so the bare pattern id is not enough to act on.
/// Operation: registry lookup with id fallback.
fn boilerplate_detail(pattern_id: &str) -> String {
    match crate::domain::rule_cards::find_rule_card(pattern_id) {
        Some(card) => format!("{} {}", card.id, card.title),
        None => pattern_id.to_string(),
    }
}

pub(super) fn srp_category_detail(f: &SrpFinding) -> (&'static str, String) {
    match (&f.kind, &f.details) {
        (
            SrpFindingKind::StructCohesion,
            SrpFindingDetails::StructCohesion {
                struct_name, lcom4, ..
            },
        ) => ("SRP_STRUCT", format!("{struct_name}: LCOM4={lcom4}")),
        (
            SrpFindingKind::ModuleLength,
            SrpFindingDetails::ModuleLength {
                production_lines, ..
            },
        ) => ("SRP_MODULE", format!("{production_lines} lines")),
        (
            SrpFindingKind::ParameterCount,
            SrpFindingDetails::ParameterCount {
                parameter_count, ..
            },
        ) => ("SRP_PARAMS", format!("{parameter_count} params")),
        (SrpFindingKind::TopiclessName, SrpFindingDetails::TopiclessName { module }) => (
            "SRP_NAME",
            format!("{module}: says nothing about its content"),
        ),
        (SrpFindingKind::Structural, SrpFindingDetails::Structural { code, .. }) => {
            ("SRP_STRUCTURAL", code.clone())
        }
        _ => ("UNKNOWN", f.common.message.clone()),
    }
}

pub(super) fn coupling_category_detail(f: &CouplingFinding) -> (&'static str, String) {
    match &f.details {
        CouplingFindingDetails::Cycle { modules } => ("CYCLE", modules.join(" -> ")),
        CouplingFindingDetails::SdpViolation {
            from_module,
            to_module,
            ..
        } => ("SDP", format!("{from_module} -> {to_module}")),
        CouplingFindingDetails::ThresholdExceeded {
            module_name,
            breach,
        } => ("COUPLING", format!("{module_name} {}", breach.describe())),
        CouplingFindingDetails::Structural { code, .. } => ("COUPLING_STRUCTURAL", code.clone()),
    }
}

pub(super) fn tq_category(kind: &TqFindingKind) -> &'static str {
    kind.meta().findings_list_category
}
