mod architecture;
mod coupling;
mod dry;
mod files;
mod srp;
pub(crate) mod structural;
pub(crate) mod summary;
pub(crate) mod tq;
mod views;

use std::fmt::Write;

use architecture::{build_architecture_view, format_architecture_section};
use coupling::{build_coupling_table_view, build_coupling_view, format_coupling_section};
use dry::{build_dry_view, format_dry_section};
use files::{format_files_section, format_notes, FileLengths, Measured};
use srp::{build_srp_view, format_srp_section};
use structural::format_structural_section;
use summary::format_summary_section;
use tq::{build_tq_view, format_tq_section};

use colored::Colorize;

use crate::adapters::analyzers::iosp::FunctionAnalysis;
use crate::adapters::report::measured_rows::{against, measured_line, nearly_full_note};
use crate::domain::analysis_data::{FileRecord, FunctionRecord, ModuleCouplingRecord};
use crate::domain::findings::{
    ArchitectureFinding, ComplexityFinding, CouplingFinding, DryFinding, IospFinding,
    OrphanSuppression, SrpFinding, TqFinding,
};
use crate::ports::reporter::{ReporterImpl, Snapshot};
use crate::report::findings_list::{orphan_to_finding_entry, FindingEntry};

use super::Summary;

use views::{ArchitectureView, CouplingTableView, CouplingView, DryView, SrpView, TqView};

/// Text reporter — produces plain-text output for the terminal. Compact
/// mode shows summary + coupling table + flat findings list; verbose
/// mode adds per-file function listings + per-dim detail sections +
/// cross-dim Structural section.
///
/// `build_*` methods produce typed Views (pure data, no markup).
/// `publish` consumes the Views via `format_*_section` helpers and
/// composes the final string.
pub struct TextReporter<'a> {
    pub(crate) summary: &'a Summary,
    pub(crate) function_analyses: &'a [FunctionAnalysis],
    pub(crate) findings_entries: &'a [FindingEntry],
    pub(crate) verbose: bool,
    pub(crate) suggestions_text: Option<&'a str>,
}

impl<'a> ReporterImpl for TextReporter<'a> {
    type Output = String;

    type IospView = ();
    type ComplexityView = ();
    type DryView = DryView;
    type SrpView = SrpView;
    type CouplingView = CouplingView;
    type TestQualityView = TqView;
    type ArchitectureView = ArchitectureView;
    type OrphanView = Vec<FindingEntry>;
    type IospDataView = ();
    type ComplexityDataView = std::collections::HashMap<(String, usize, String), Vec<String>>;
    type CouplingDataView = CouplingTableView;
    type FilesDataView = FileLengths;

    fn build_iosp(&self, _: &[IospFinding]) {}
    fn build_complexity(&self, _: &[ComplexityFinding]) {}
    fn build_dry(&self, findings: &[DryFinding]) -> DryView {
        build_dry_view(findings)
    }
    fn build_srp(&self, findings: &[SrpFinding]) -> SrpView {
        build_srp_view(findings)
    }
    fn build_coupling(&self, findings: &[CouplingFinding]) -> CouplingView {
        build_coupling_view(findings)
    }
    fn build_test_quality(&self, findings: &[TqFinding]) -> TqView {
        build_tq_view(findings)
    }
    fn build_architecture(&self, findings: &[ArchitectureFinding]) -> ArchitectureView {
        build_architecture_view(findings)
    }
    fn build_orphans(&self, suppressions: &[OrphanSuppression]) -> Vec<FindingEntry> {
        suppressions.iter().map(orphan_to_finding_entry).collect()
    }
    fn build_iosp_data(&self, _: &[FunctionRecord]) {}
    fn build_complexity_data(
        &self,
        functions: &[FunctionRecord],
    ) -> std::collections::HashMap<(String, usize, String), Vec<String>> {
        let mut by_key: std::collections::HashMap<_, Vec<String>> = Default::default();
        functions.iter().for_each(|f| {
            let key = (f.file.clone(), f.line, f.qualified_name.clone());
            by_key.entry(key).or_default().push(measured_line(f));
        });
        by_key
    }
    fn build_files_data(&self, files: &[FileRecord]) -> FileLengths {
        let length = |f: &FileRecord| {
            let full = if f.nearly_full { ", nearly full" } else { "" };
            let lines = against(f.production_lines, Some(f.length_limit));
            (f.file.clone(), format!("{lines} lines{full}"))
        };
        FileLengths {
            by_path: files.iter().map(length).collect(),
            notes: files
                .iter()
                .filter(|f| f.nearly_full)
                .map(nearly_full_note)
                .collect(),
        }
    }

    fn build_coupling_data(&self, modules: &[ModuleCouplingRecord]) -> CouplingTableView {
        build_coupling_table_view(modules)
    }

    fn publish(&self, snapshot: Snapshot<Self>) -> String {
        let Snapshot {
            iosp: (),
            complexity: (),
            dry,
            srp,
            coupling,
            test_quality,
            architecture,
            orphans,
            iosp_data: (),
            complexity_data,
            coupling_data,
            files_data,
        } = snapshot;
        // `findings_entries` is `collect_all_findings(...)`, which ALREADY
        // includes the orphan entries (its `publish` appends them). So the
        // compact list and the summary use it as-is — appending `orphans`
        // here again would double-count every orphan (issue #36). The
        // snapshot `orphans` is used only for the verbose dedicated section.
        let mut all_entries: Vec<FindingEntry> = self.findings_entries.to_vec();
        all_entries.sort_by(|a, b| a.file.cmp(&b.file).then(a.line.cmp(&b.line)));
        let mut out = String::new();
        out.push_str(&format_summary_section(self.summary, &all_entries));
        out.push_str(&format_coupling_section(
            &coupling,
            &coupling_data,
            self.verbose,
        ));
        if self.verbose {
            out.push_str(&format_files_section(
                self.function_analyses,
                true,
                &Measured {
                    functions: complexity_data,
                    files: files_data.by_path,
                },
            ));
            out.push_str(&format_dry_section(&dry));
            out.push_str(&format_srp_section(&srp));
            out.push_str(&format_tq_section(&test_quality));
            out.push_str(&format_structural_section(
                &srp.structural_rows,
                &coupling.structural_rows,
            ));
            out.push_str(&format_architecture_section(&architecture));
            out.push_str(&format_orphan_suppressions_section(&orphans));
        } else {
            out.push_str(&format_findings_list(&all_entries));
        }
        out.push_str(&format_notes(&files_data.notes));
        if !all_entries.is_empty() {
            out.push_str(&coverage_hint(self.summary.tq_untested_call_graph_only));
            out.push_str(&suppression_footer());
        }
        if let Some(s) = self.suggestions_text {
            out.push_str(s);
        }
        out
    }
}

/// Footer shown whenever findings remain: fixing is the expectation,
/// suppression the last resort. Points at `--explain <RULE-ID>` (the rule
/// card with fix forms) and `--explain allow` — it renders last, so it is
/// what survives an agent's `| tail` truncation. Deliberately prints no
/// paste-ready suppression so silencing isn't the path of least resistance.
/// Operation: constant string.
fn suppression_footer() -> String {
    "\n── Fix the findings above. Suppression is a last resort — it needs a written\n   \
     reason and re-fires when the code worsens.\n   \
     Rule details:       rustqual --explain <RULE-ID>   (e.g. rustqual --explain BP-009)\n   \
     Suppression syntax: rustqual --explain allow\n"
        .to_string()
}

/// Told when `untested` findings were derived without a coverage report — or
/// without one that covered them.
///
/// TQ-003 asks whether a test reaches the function, and without a report it can
/// only answer from the call graph, which does not follow a macro it cannot
/// expand, a trait object, or generated code. Counting the findings rather than
/// asking whether a report exists is the point: partial coverage is the normal
/// case, and a report naming some other function says nothing about this one.
/// Operation: count check + message, no own calls.
fn coverage_hint(call_graph_only: usize) -> String {
    if call_graph_only == 0 {
        return String::new();
    }
    format!(
        "\n── Coverage did not answer {call_graph_only} of the TQ_UNTESTED findings above: no\n   \
         report names those functions, so the call graph decided alone. A\n   \
         --coverage <lcov> report that covers them would settle it — a function\n   \
         a test reaches only through a macro, a trait object or generated code\n   \
         is invisible here, but recorded there.\n"
    )
}

/// Format the findings list with heading.
pub(super) fn format_findings_list(entries: &[FindingEntry]) -> String {
    if entries.is_empty() {
        return String::new();
    }
    let n = entries.len();
    let heading = format!("\n═══ {} Finding{} ═══", n, if n == 1 { "" } else { "s" });
    let mut out = String::new();
    let _ = writeln!(out, "{}", heading.bold());
    entries.iter().for_each(|e| {
        let detail = if e.function_name.is_empty() {
            e.detail.clone()
        } else if e.detail.is_empty() {
            format!("in {}", e.function_name)
        } else {
            format!("{}  in {}", e.detail, e.function_name)
        };
        if e.file.is_empty() {
            let _ = writeln!(out, "  {}  {}", e.category, detail);
        } else {
            let _ = writeln!(out, "  {}:{}  {}  {}", e.file, e.line, e.category, detail);
        }
    });
    out
}

/// Verbose path renders one section per dimension; orphan suppressions
/// have no dedicated dimension section, so without this filtered list
/// a verbose run would fail (default-fail counts orphans) without
/// printing the file/line/reason needed to fix them.
fn format_orphan_suppressions_section(entries: &[FindingEntry]) -> String {
    let orphans: Vec<&FindingEntry> = entries
        .iter()
        .filter(|e| e.category == "ORPHAN_SUPPRESSION")
        .collect();
    if orphans.is_empty() {
        return String::new();
    }
    let n = orphans.len();
    let heading = format!(
        "\n═══ {} Orphan Suppression{} ═══",
        n,
        if n == 1 { "" } else { "s" }
    );
    let mut out = String::new();
    let _ = writeln!(out, "{}", heading.bold());
    orphans.iter().for_each(|e| {
        let _ = writeln!(out, "  {}:{}  {}", e.file, e.line, e.detail);
    });
    out
}

// ── Public entry points ────────────────────────────────────────────

/// Print the analysis as a plain-text terminal report. Uses the
/// `TextReporter` ReporterImpl to render, then writes once.
///
/// `findings_entries` is a pre-collected list of all findings (built
/// by the caller via `findings_list::collect_all_findings`) so the
/// summary's inline-location hints and the compact mode share the
/// same source. `suggestions_text` is appended after the report body
/// when `Some`.
pub fn print_text(
    analysis: &super::AnalysisResult,
    findings_entries: &[FindingEntry],
    verbose: bool,
    suggestions_text: Option<&str>,
) {
    use crate::ports::Reporter;
    let reporter = TextReporter {
        summary: &analysis.summary,
        function_analyses: &analysis.results,
        findings_entries,
        verbose,
        suggestions_text,
    };
    print!("{}", reporter.render(&analysis.findings, &analysis.data));
}

#[cfg(test)]
mod tests;
