//! HTML Complexity section: per-function complexity metrics + warning
//! issues. Joins the flagged-keys View (from findings) with the
//! function rows (from data) — a function is rendered when a finding
//! concerns it, and its issues are what the findings report.

use super::html_escape;
use super::views::{
    HtmlComplexityDataView, HtmlComplexityFunctionRow, HtmlComplexityKey, HtmlComplexityView,
};
use crate::domain::analysis_data::{ComplexityMetricsRecord, FunctionRecord};
use crate::domain::findings::{ComplexityFinding, ComplexityFindingKind};

/// Project ComplexityFindings into a list of (file, line, kind) lookup
/// keys. A magic number's line is its own, not the function's.
pub(super) fn build_complexity_view(findings: &[ComplexityFinding]) -> HtmlComplexityView {
    let flagged_keys = findings
        .iter()
        .map(|f| HtmlComplexityKey {
            file: f.common.file.clone(),
            line: f.common.line,
            function: f.function.clone(),
            kind: f.kind,
        })
        .collect();
    HtmlComplexityView { flagged_keys }
}

/// Project function records into the complexity data view.
pub(super) fn build_complexity_data_view(functions: &[FunctionRecord]) -> HtmlComplexityDataView {
    let functions = functions
        .iter()
        .map(|f| {
            let metrics = f.complexity.as_ref();
            let count = |of: fn(&ComplexityMetricsRecord) -> usize| metrics.map(of).unwrap_or(0);
            let numbers = metrics
                .map(|m| m.magic_numbers.iter())
                .into_iter()
                .flatten();
            HtmlComplexityFunctionRow {
                qualified_name: f.qualified_name.clone(),
                file: f.file.clone(),
                line: f.line,
                cognitive: count(|m| m.cognitive_complexity),
                cyclomatic: count(|m| m.cyclomatic_complexity),
                max_nesting: count(|m| m.max_nesting),
                function_lines: count(|m| m.function_lines),
                parameter_count: f.parameter_count,
                limits: f.limits,
                magic_numbers: numbers.map(|n| (n.value.clone(), n.line)).collect(),
                unsafe_blocks: count(|m| m.unsafe_blocks),
                error_counts: [
                    count(|m| m.unwrap_count),
                    count(|m| m.expect_count),
                    count(|m| m.panic_count),
                    count(|m| m.todo_count),
                ],
            }
        })
        .collect();
    HtmlComplexityDataView { functions }
}

/// What of `row` the findings report, or `None` if none concerns it: one at
/// its line, or one of its magic numbers. Measured is not reported: an excused
/// number, or an `unwrap` in a test, is no issue.
/// Operation: matching and formatting, no own calls.
fn issues_of(keys: &[HtmlComplexityKey], row: &HtmlComplexityFunctionRow) -> Option<String> {
    let in_file = || {
        keys.iter()
            .filter(|k| k.file == row.file && k.function == row.qualified_name)
    };
    let at_row =
        |kind: ComplexityFindingKind| in_file().any(|k| k.line == row.line && k.kind == kind);
    let is_magic = |k: &&HtmlComplexityKey| k.kind == ComplexityFindingKind::MagicNumber;
    let magic_lines: Vec<usize> = in_file().filter(is_magic).map(|k| k.line).collect();
    let numbers: Vec<String> = row
        .magic_numbers
        .iter()
        .filter(|(_, line)| magic_lines.contains(line))
        .map(|(value, line)| format!("{value} (line {line})"))
        .collect();
    let at_line = in_file().any(|k| k.line == row.line && !is_magic(&k));
    if numbers.is_empty() && !at_line {
        return None;
    }
    let limits = [
        ComplexityFindingKind::Cognitive,
        ComplexityFindingKind::Cyclomatic,
        ComplexityFindingKind::NestingDepth,
        ComplexityFindingKind::FunctionLength,
    ];
    let over = limits.into_iter().filter(|k| at_row(*k));
    let over: Vec<&str> = over.map(|k| k.meta().description).collect();
    let over = (!over.is_empty()).then(|| over.join("; "));
    let magic = (!numbers.is_empty()).then(|| format!("magic: {}", numbers.join(", ")));
    let unsafe_blocks =
        at_row(ComplexityFindingKind::Unsafe).then(|| format!("{} unsafe", row.unsafe_blocks));
    let labels = [
        "unwrap",
        "expect",
        "panic/unreachable",
        "todo/unimplemented",
    ];
    let errors = at_row(ComplexityFindingKind::ErrorHandling).then(|| {
        let parts = row.error_counts.iter().zip(labels);
        let parts: Vec<String> = parts
            .filter(|(count, _)| **count > 0)
            .map(|(count, label)| format!("{count}{label}"))
            .collect();
        parts.join(", ")
    });
    // Another function on the line may have the error-handling finding.
    let errors = errors.filter(|parts| !parts.is_empty());
    let issues: Vec<String> = [over, magic, unsafe_blocks, errors]
        .into_iter()
        .flatten()
        .collect();
    Some(match issues.is_empty() {
        true => "\u{2014}".to_string(),
        false => issues.join("; "),
    })
}

/// Format the complexity section: the rows a finding concerns, with what is
/// reported of them. The heading counts findings, two of one function as two.
pub(super) fn format_complexity_section(
    finding_view: &HtmlComplexityView,
    data_view: &HtmlComplexityDataView,
) -> String {
    let reported = |row: &HtmlComplexityFunctionRow| issues_of(&finding_view.flagged_keys, row);
    let warnings: Vec<(&HtmlComplexityFunctionRow, String)> = data_view
        .functions
        .iter()
        .filter_map(|f| reported(f).map(|issues| (f, issues)))
        .collect();
    let mut html = String::new();
    html.push_str(&format!(
        "<details>\n<summary>Complexity \u{2014} {} Finding{}</summary>\n\
         <div class=\"detail-content\">\n",
        finding_view.flagged_keys.len(),
        if finding_view.flagged_keys.len() == 1 {
            ""
        } else {
            "s"
        },
    ));
    if warnings.is_empty() {
        html.push_str("<p class=\"empty-state\">No complexity warnings.</p>\n");
    } else {
        html.push_str(
            "<table>\n<thead><tr><th>Function</th><th>File</th><th>Line</th>\
             <th>Cognitive</th><th>Cyclomatic</th><th>Nesting</th>\
             <th>Lines</th><th>Issues</th></tr></thead>\n<tbody>\n",
        );
        warnings.iter().for_each(|(f, issues)| {
            html.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td>\
                 <td>{}</td><td>{}</td><td>{}</td></tr>\n",
                html_escape(&f.qualified_name),
                html_escape(&f.file),
                f.line,
                f.cognitive,
                f.cyclomatic,
                f.max_nesting,
                f.function_lines,
                html_escape(issues),
            ));
        });
        html.push_str("</tbody></table>\n");
    }
    html.push_str("</div>\n</details>\n\n");
    html
}
