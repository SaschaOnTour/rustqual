//! Per-dim detail formatters: take a typed Finding's `details` enum
//! and produce a `(category, detail)` pair for the AI envelope.

use crate::config::Config;
use crate::domain::findings::{
    ComplexityFinding, ComplexityFindingKind, CouplingFinding, CouplingFindingDetails, DryFinding,
    DryFindingDetails, DuplicateParticipant, FragmentParticipant, SrpFinding, SrpFindingDetails,
    TqFinding, TqFindingKind,
};

pub(super) fn complexity_category_detail(f: &ComplexityFinding) -> (&'static str, String) {
    let detail = match f.kind {
        ComplexityFindingKind::Cognitive
        | ComplexityFindingKind::Cyclomatic
        | ComplexityFindingKind::NestingDepth
        | ComplexityFindingKind::FunctionLength => {
            format!("{} (max {})", f.metric_value, f.threshold)
        }
        ComplexityFindingKind::MagicNumber
        | ComplexityFindingKind::Unsafe
        | ComplexityFindingKind::ErrorHandling => f.common.message.clone(),
    };
    (f.kind.meta().ai_category, detail)
}

pub(super) fn tq_category_detail(f: &TqFinding) -> (&'static str, String) {
    // In `detail` rather than as its own key: every entry of every dimension
    // shares one shape here, and a key only TQ carries would drop the whole
    // findings table into the per-entry fallback. `--format json` has the
    // structured field.
    let detail = match f.kind {
        TqFindingKind::Untested => format!("{} [{}]", f.common.message, f.coverage.json()),
        _ => f.common.message.clone(),
    };
    (f.kind.meta().ai_category, detail)
}

/// A partner as the detail names it: its function, and where it stands, the
/// column 0-based as given and shown 1-based, so that two partners on one
/// line are told apart.
/// Operation: formatting.
fn partner(function: &str, (file, line, column): (&str, usize, usize)) -> String {
    format!("{function} ({file}:{line}:{})", column + 1)
}

/// What a duplicate finding says about its partners. In a near-duplicate
/// finding the functions on the same side are exact copies of this one and
/// those on the other side only resemble it, so the two are named apart.
/// Operation: partitions the partners and formats them, no own calls.
fn duplicate_detail(
    f: &DryFinding,
    participants: &[DuplicateParticipant],
    similarity: Option<f64>,
) -> String {
    let own_side = participants
        .iter()
        .enumerate()
        .find(|(index, _)| f.is_own(*index))
        .and_then(|(_, p)| p.side);
    let partners = |same_side: bool| {
        let locations: Vec<String> = participants
            .iter()
            .enumerate()
            .filter(|(index, p)| !f.is_own(*index) && (p.side == own_side) == same_side)
            .map(|(_, p)| {
                let at = &p.function_at;
                partner(&p.function_name, (&p.file, at.line, at.column))
            })
            .collect();
        locations.join(", ")
    };
    let identical = partners(true);
    let Some(similarity) = similarity else {
        return match identical.is_empty() {
            true => "exact".to_string(),
            false => format!("exact with {identical}"),
        };
    };
    let similar = format!(
        "similar ({:.0}%) to {}",
        similarity * 100.0,
        partners(false)
    );
    match identical.is_empty() {
        true => similar,
        false => format!("{similar}; identical to {identical}"),
    }
}

/// What a fragment finding says about the other places of its fragment.
/// Operation: filters and formats the partners, no own calls.
fn fragment_detail(
    f: &DryFinding,
    participants: &[FragmentParticipant],
    statements: usize,
) -> String {
    let partners: Vec<String> = participants
        .iter()
        .enumerate()
        .filter(|(index, _)| !f.is_own(*index))
        .map(|(_, p)| partner(&p.function_name, (&p.file, p.line, p.column)))
        .collect();
    match partners.is_empty() {
        true => format!("{statements} stmts"),
        false => format!("{statements} stmts also in {}", partners.join(", ")),
    }
}

pub(super) fn dry_category_detail(f: &DryFinding) -> (&'static str, String) {
    match &f.details {
        DryFindingDetails::Duplicate {
            participants,
            similarity,
            ..
        } => ("duplicate", duplicate_detail(f, participants, *similarity)),
        DryFindingDetails::Fragment {
            participants,
            statement_count,
            ..
        } => (
            "fragment",
            fragment_detail(f, participants, *statement_count),
        ),
        DryFindingDetails::DeadCode {
            qualified_name,
            suggestion,
            ..
        } => {
            let s = suggestion.clone().unwrap_or_default();
            let detail = if s.is_empty() {
                qualified_name.clone()
            } else {
                format!("{qualified_name} ({s})")
            };
            ("dead_code", detail)
        }
        DryFindingDetails::DeadType {
            name,
            item,
            suggestion,
            ..
        } => {
            let category = match f.kind {
                crate::domain::findings::DryFindingKind::FieldUnread
                | crate::domain::findings::DryFindingKind::FieldTestOnly => "unread_field",
                _ => "dead_type",
            };
            (category, format!("{item} {name} ({suggestion})"))
        }
        DryFindingDetails::Wildcard { module_path, .. } => ("wildcard_import", module_path.clone()),
        DryFindingDetails::Boilerplate {
            pattern_id,
            suggestion,
            ..
        } => (
            "boilerplate",
            format!("{pattern_id}: {} — {suggestion}", f.common.message),
        ),
        DryFindingDetails::RepeatedMatch { enum_name, .. } => ("repeated_match", enum_name.clone()),
    }
}

pub(super) fn srp_category_detail(f: &SrpFinding, config: &Config) -> (&'static str, String) {
    match &f.details {
        SrpFindingDetails::StructCohesion {
            struct_name,
            lcom4,
            method_count,
            ..
        } => (
            "srp_struct",
            format!("{struct_name}: LCOM4={lcom4}, methods={method_count}"),
        ),
        SrpFindingDetails::ModuleLength {
            module,
            production_lines,
            length_limit,
            independent_clusters,
            ..
        } => {
            let length_part = format!("{production_lines} lines (max {length_limit})");
            let cluster_part = if *independent_clusters > config.srp.max_independent_clusters {
                format!(
                    ", {independent_clusters} independent clusters (max {})",
                    config.srp.max_independent_clusters
                )
            } else {
                String::new()
            };
            (
                "srp_module",
                format!("{module}: {length_part}{cluster_part}"),
            )
        }
        SrpFindingDetails::ParameterCount {
            function_name,
            parameter_count,
        } => (
            "srp_params",
            format!(
                "{function_name}: {parameter_count} (max {})",
                config.srp.max_parameters
            ),
        ),
        SrpFindingDetails::TopiclessName { module } => (
            "srp_name",
            format!("{module}: says nothing about its content"),
        ),
        SrpFindingDetails::Structural { code, detail, .. } => {
            ("structural", format!("{code}: {detail}"))
        }
    }
}

pub(super) fn coupling_category_detail(f: &CouplingFinding) -> (&'static str, String) {
    match &f.details {
        CouplingFindingDetails::Cycle { modules } => ("cycle", modules.join(" -> ")),
        CouplingFindingDetails::SdpViolation {
            from_module,
            to_module,
            from_instability,
            to_instability,
        } => (
            "sdp_violation",
            format!(
                "{from_module} -> {to_module} (stable I={from_instability:.2} imports unstable I={to_instability:.2})"
            ),
        ),
        CouplingFindingDetails::ThresholdExceeded {
            module_name,
            breach,
        } => ("coupling", format!("{module_name}: {}", breach.describe())),
        CouplingFindingDetails::Structural { code, detail, .. } => {
            ("structural", format!("{code}: {detail}"))
        }
    }
}
