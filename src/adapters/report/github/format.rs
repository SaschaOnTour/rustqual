//! Format functions: convert per-dim view rows into
//! `::level file=,line=::msg\n` annotation lines for GitHub Actions.

use super::views::{
    GithubArchitectureView, GithubComplexityView, GithubCouplingRow, GithubCouplingView,
    GithubDetailListView, GithubDetailRow, GithubDryView, GithubIospView, GithubSrpRow,
    GithubSrpView, GithubTqView,
};
use crate::domain::findings::{
    ComplexityFindingKind, CouplingFindingDetails, DryFindingDetails, SrpFindingDetails,
};
use crate::domain::Severity;

pub(crate) fn format_iosp(view: &GithubIospView) -> String {
    let mut out = String::new();
    view.rows.iter().for_each(|r| {
        let logic: Vec<String> = r
            .logic_locations
            .iter()
            .map(|(k, ln)| format!("{k} (line {ln})"))
            .collect();
        let calls: Vec<String> = r
            .call_locations
            .iter()
            .map(|(n, ln)| format!("{n} (line {ln})"))
            .collect();
        let effort = r
            .effort_score
            .map(|e| format!(", effort={e:.1}"))
            .unwrap_or_default();
        let msg = format!(
            "IOSP violation: logic=[{}], calls=[{}]{effort}",
            logic.join(", "),
            calls.join(", "),
        );
        out.push_str(&located(
            level_of(&r.severity),
            (&r.file, r.line, r.column),
            &msg,
        ));
    });
    out
}

pub(crate) fn format_complexity(view: &GithubComplexityView) -> String {
    let mut out = String::new();
    view.rows.iter().for_each(|r| {
        out.push_str(&located(
            complexity_level(r.kind),
            (&r.file, r.line, r.column),
            &r.message,
        ));
    });
    out
}

pub(crate) fn format_dry(view: &GithubDryView) -> String {
    format_detail_view(view, format_dry_message)
}

pub(crate) fn format_srp(view: &GithubSrpView) -> String {
    format_detail_view(view, format_srp_message)
}

pub(crate) fn format_coupling(view: &GithubCouplingView) -> String {
    format_detail_view(view, format_coupling_message)
}

fn format_detail_view<D>(
    view: &GithubDetailListView<D>,
    msg: impl Fn(&GithubDetailRow<D>) -> String,
) -> String {
    let mut out = String::new();
    view.rows.iter().for_each(|r| {
        out.push_str(&located(
            level_of(&r.severity),
            (&r.file, r.line, r.column),
            &msg(r),
        ));
    });
    out
}

fn format_dry_message(r: &GithubDetailRow<DryFindingDetails>) -> String {
    match &r.details {
        DryFindingDetails::Duplicate { participants, .. } => {
            let names: Vec<&str> = participants
                .iter()
                .map(|p| p.function_name.as_str())
                .collect();
            format!("Duplicate functions: {}", names.join(", "))
        }
        DryFindingDetails::Fragment {
            participants,
            statement_count,
            ..
        } => {
            let names: Vec<&str> = participants
                .iter()
                .map(|p| p.function_name.as_str())
                .collect();
            format!(
                "Duplicate fragment ({statement_count} stmts): {}",
                names.join(", ")
            )
        }
        _ => r.fallback_message.clone(),
    }
}

fn format_srp_message(r: &GithubSrpRow) -> String {
    match &r.details {
        SrpFindingDetails::StructCohesion {
            struct_name,
            lcom4,
            method_count,
            ..
        } => {
            format!("SRP cohesion: {struct_name} has LCOM4={lcom4}, methods={method_count}")
        }
        SrpFindingDetails::ModuleLength {
            module,
            production_lines,
            independent_clusters,
            ..
        } => {
            format!(
                "SRP module length: {module} has {production_lines} lines, {independent_clusters} independent clusters"
            )
        }
        SrpFindingDetails::ParameterCount {
            function_name,
            parameter_count,
        } => {
            format!("SRP params: '{function_name}' has {parameter_count} parameters — reduce parameter count")
        }
        SrpFindingDetails::TopiclessName { module } => {
            format!("SRP name: module `{module}` says nothing about its content — name it after what it does")
        }
        _ => r.fallback_message.clone(),
    }
}

fn format_coupling_message(r: &GithubCouplingRow) -> String {
    match &r.details {
        CouplingFindingDetails::Cycle { modules } => {
            format!("Coupling cycle: {}", modules.join(" \u{2192} "))
        }
        CouplingFindingDetails::SdpViolation {
            from_module,
            to_module,
            from_instability,
            to_instability,
        } => {
            format!(
                "SDP violation: {from_module} (I={from_instability:.2}) depends on {to_module} (I={to_instability:.2})"
            )
        }
        CouplingFindingDetails::ThresholdExceeded {
            module_name,
            breach,
        } => {
            format!(
                "Coupling limit exceeded: {module_name}, {}",
                breach.describe()
            )
        }
        _ => r.fallback_message.clone(),
    }
}

pub(crate) fn format_tq(view: &GithubTqView) -> String {
    format_detail_view(view, |r| r.fallback_message.clone())
}

pub(crate) fn format_architecture(view: &GithubArchitectureView) -> String {
    format_detail_view(view, |r| {
        format!("{} \u{2014} {}", r.details, r.fallback_message)
    })
}

pub(crate) fn format_orphan_suppressions(
    orphans: &[crate::domain::findings::OrphanSuppression],
) -> String {
    let mut out = String::new();
    orphans.iter().for_each(|w| {
        let dims: String = if w.dimensions.is_empty() {
            "<all>".into()
        } else {
            w.dimensions
                .iter()
                .map(|d| d.to_string())
                .collect::<Vec<_>>()
                .join(",")
        };
        use crate::domain::findings::OrphanKind;
        let spec = w.marker_spec(&dims);
        let msg = match w.kind {
            OrphanKind::Stale => match &w.reason {
                Some(r) => {
                    format!("Stale {spec} marker — no finding in window. Reason: {r}")
                }
                None => format!("Stale {spec} marker — no finding in window."),
            },
            OrphanKind::PinTooLoose => format!(
                "Too-loose {spec} pin — {}",
                w.reason
                    .as_deref()
                    .unwrap_or("tighten the pin or remove it")
            ),
        };
        out.push_str(&located("warning", (&w.file, w.line, None), &msg));
    });
    out
}

fn level_of(s: &Severity) -> &'static str {
    s.levels().github
}

fn complexity_level(kind: ComplexityFindingKind) -> &'static str {
    // Threshold breaches are notices; smell findings (magic numbers,
    // unsafe, error handling) are warnings. Severity stays Medium
    // across the board.
    match kind {
        ComplexityFindingKind::Cognitive
        | ComplexityFindingKind::Cyclomatic
        | ComplexityFindingKind::NestingDepth
        | ComplexityFindingKind::FunctionLength => "notice",
        ComplexityFindingKind::MagicNumber
        | ComplexityFindingKind::Unsafe
        | ComplexityFindingKind::ErrorHandling => "warning",
    }
}

/// An annotation at `(file, line, column)`, the column 1-based; one without a
/// place where the finding has none.
fn located(level: &str, (file, line, column): (&str, usize, Option<usize>), msg: &str) -> String {
    if file.is_empty() || line == 0 {
        return format!("::{level}::{}\n", escape_data(msg));
    }
    let col = column.map(|c| format!(",col={c}")).unwrap_or_default();
    format!(
        "::{level} file={},line={line}{col}::{}\n",
        escape_property(file),
        escape_data(msg),
    )
}

/// A `::notice` for each nearly full file: information, not a finding.
pub(crate) fn format_nearly_full(files: &[crate::domain::analysis_data::FileRecord]) -> String {
    let note = crate::adapters::report::measured_rows::nearly_full_note;
    files
        .iter()
        .filter(|f| f.nearly_full)
        .map(|f| located("notice", (&f.file, 1, None), &note(f)))
        .collect()
}

/// Escape a message body so GitHub Actions does not parse it as a
/// further workflow-command boundary. `%`, CR, LF must be encoded.
/// Reference: https://docs.github.com/en/actions/learn-github-actions/workflow-commands-for-github-actions
fn escape_data(s: &str) -> String {
    s.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

/// Escape a property value (between `file=` and the next `,` or `::`).
/// In addition to data escaping, `,` and `:` must be encoded.
fn escape_property(s: &str) -> String {
    escape_data(s).replace(',', "%2C").replace(':', "%3A")
}
