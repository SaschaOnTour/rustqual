//! AI-targeted output (TOON-encoded or compact JSON).

mod details;
mod format;
mod output;
mod rows;

pub use rows::{AiArchRow, AiComplexityRow, AiCouplingRow, AiDryRow, AiIospRow, AiSrpRow, AiTqRow};

pub(crate) use format::{
    format_arch_entry, format_complexity_entry, format_coupling_entry, format_dry_entry,
    format_iosp_entry, format_srp_entry, format_tq_entry,
};

use serde_json::Value;

use crate::config::Config;
use crate::domain::analysis_data::{FileRecord, FunctionRecord, ModuleCouplingRecord};
use crate::domain::findings::{
    ArchitectureFinding, ComplexityFinding, CouplingFinding, DryFinding, IospFinding,
    OrphanSuppression, SrpFinding, SrpFindingDetails, TqFinding,
};
use crate::domain::AnalysisData;
use crate::ports::reporter::{ReporterImpl, Snapshot};
use crate::ports::Reporter;
use crate::report::{AnalysisResult, Summary};

/// Output format for `AiReporter`. TOON is the default human/LLM-friendly
/// compact encoding; JSON is the same envelope as a single-line compact
/// JSON string (no pretty-printing — both formats prioritise token
/// efficiency for LLM prompts).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiOutputFormat {
    Toon,
    Json,
}

/// AI-targeted reporter. Orphan entries flow through the trait via
/// `build_orphans` → `Snapshot::orphans` → `publish`.
pub struct AiReporter<'a> {
    pub(crate) config: &'a Config,
    /// How `untested` was answered across the run — see
    /// `Summary::coverage_mode`.
    pub(crate) coverage_mode: &'static str,
    /// See `Summary::index_not_used`.
    pub(crate) index_not_used: bool,
    pub(crate) data: &'a AnalysisData,
    /// The run's summary, shown as `json` shows it.
    pub(crate) summary: &'a Summary,
    pub(crate) format: AiOutputFormat,
}

impl<'a> AiReporter<'a> {
    /// The function an SRP finding is reported at: the one it names, none
    /// for a finding about a whole file (it stands at its line 1), else the
    /// one at its line.
    fn srp_function_name(&self, f: &SrpFinding) -> String {
        match &f.details {
            SrpFindingDetails::ParameterCount { function_name, .. } => function_name.clone(),
            _ if f.kind.names_a_file() => String::new(),
            _ => self.function_name_at(&f.common.file, f.common.line),
        }
    }

    fn function_name_at(&self, file: &str, line: usize) -> String {
        self.data
            .functions
            .iter()
            .filter(|fr| fr.file == file && fr.line == line)
            .map(|fr| fr.qualified_name.clone())
            // Where two share the line, the same one in every order.
            .min()
            .unwrap_or_default()
    }

    /// The function a DRY finding is reported at: by line, else by the
    /// participant the finding sits on.
    fn dry_function_name(&self, f: &DryFinding) -> String {
        Some(self.function_name_at(&f.common.file, f.common.line))
            .filter(|name| !name.is_empty())
            .or_else(|| f.participant_name().map(str::to_string))
            .unwrap_or_default()
    }
}

impl<'a> ReporterImpl for AiReporter<'a> {
    type Output = String;

    type IospView = Vec<AiIospRow>;
    type ComplexityView = Vec<AiComplexityRow>;
    type DryView = Vec<AiDryRow>;
    type SrpView = Vec<AiSrpRow>;
    type CouplingView = Vec<AiCouplingRow>;
    type TestQualityView = Vec<AiTqRow>;
    type ArchitectureView = Vec<AiArchRow>;
    type OrphanView = Vec<Value>;
    type IospDataView = ();
    type ComplexityDataView = Vec<Value>;
    type CouplingDataView = Vec<Value>;
    type FilesDataView = Vec<Value>;

    fn build_iosp(&self, findings: &[IospFinding]) -> Vec<AiIospRow> {
        findings
            .iter()
            .filter(|f| !f.common.suppressed)
            .map(|f| AiIospRow {
                function_name: f.function.clone(),
                finding: f.clone(),
            })
            .collect()
    }

    fn build_complexity(&self, findings: &[ComplexityFinding]) -> Vec<AiComplexityRow> {
        findings
            .iter()
            .filter(|f| !f.common.suppressed)
            .map(|f| AiComplexityRow {
                function_name: f.function.clone(),
                finding: f.clone(),
            })
            .collect()
    }

    fn build_dry(&self, findings: &[DryFinding]) -> Vec<AiDryRow> {
        findings
            .iter()
            .filter(|f| !f.common.suppressed)
            .map(|f| AiDryRow {
                function_name: self.dry_function_name(f),
                finding: f.clone(),
            })
            .collect()
    }

    fn build_srp(&self, findings: &[SrpFinding]) -> Vec<AiSrpRow> {
        findings
            .iter()
            .filter(|f| !f.common.suppressed)
            .map(|f| AiSrpRow {
                function_name: self.srp_function_name(f),
                finding: f.clone(),
            })
            .collect()
    }

    fn build_coupling(&self, findings: &[CouplingFinding]) -> Vec<AiCouplingRow> {
        findings
            .iter()
            .filter(|f| !f.common.suppressed)
            .map(|f| AiCouplingRow {
                function_name: self.function_name_at(&f.common.file, f.common.line),
                finding: f.clone(),
            })
            .collect()
    }

    fn build_test_quality(&self, findings: &[TqFinding]) -> Vec<AiTqRow> {
        findings
            .iter()
            .filter(|f| !f.common.suppressed)
            .map(|f| AiTqRow {
                function_name: f.function_name.clone(),
                finding: f.clone(),
            })
            .collect()
    }

    fn build_architecture(&self, findings: &[ArchitectureFinding]) -> Vec<AiArchRow> {
        findings
            .iter()
            .filter(|f| !f.common.suppressed)
            .map(|f| AiArchRow { finding: f.clone() })
            .collect()
    }

    fn build_orphans(&self, suppressions: &[OrphanSuppression]) -> Vec<Value> {
        output::orphan_suppression_entries(suppressions)
    }
    fn build_iosp_data(&self, _: &[FunctionRecord]) {}
    fn build_complexity_data(&self, functions: &[FunctionRecord]) -> Vec<Value> {
        crate::adapters::report::measured_rows::function_rows(functions)
    }

    fn build_files_data(&self, files: &[FileRecord]) -> Vec<Value> {
        crate::adapters::report::measured_rows::file_rows(files)
    }

    fn build_coupling_data(&self, modules: &[ModuleCouplingRecord]) -> Vec<Value> {
        crate::adapters::report::measured_rows::module_rows(modules)
    }

    fn publish(&self, snapshot: Snapshot<Self>) -> String {
        let Snapshot {
            iosp,
            complexity,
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
        let cap = iosp.len()
            + complexity.len()
            + dry.len()
            + srp.len()
            + coupling.len()
            + test_quality.len()
            + architecture.len()
            + orphans.len();
        let mut all_entries: Vec<Value> = Vec::with_capacity(cap);
        all_entries.extend(iosp.into_iter().map(format_iosp_entry));
        all_entries.extend(complexity.into_iter().map(format_complexity_entry));
        all_entries.extend(dry.into_iter().map(format_dry_entry));
        all_entries.extend(srp.into_iter().map(|r| format_srp_entry(r, self.config)));
        all_entries.extend(coupling.into_iter().map(format_coupling_entry));
        all_entries.extend(test_quality.into_iter().map(format_tq_entry));
        all_entries.extend(architecture.into_iter().map(format_arch_entry));
        all_entries.extend(orphans);

        let total = all_entries.len();
        let mut value = output::header(self.coverage_mode, self.index_not_used, total);
        if total > 0 {
            value["findings_by_file"] = output::group_by_file(all_entries);
        }
        output::add_data_sections(
            &mut value,
            self.summary,
            [
                ("functions", complexity_data),
                ("files", files_data),
                ("modules", coupling_data),
            ],
        );
        match self.format {
            AiOutputFormat::Toon => toon_encode::encode_toon(&value, 0),
            AiOutputFormat::Json => {
                serde_json::to_string(&value).unwrap_or_else(|_| format!("{value}"))
            }
        }
    }
}

pub fn print_ai(analysis: &AnalysisResult, config: &Config) {
    let reporter = AiReporter {
        config,
        coverage_mode: analysis.summary.coverage_mode(),
        index_not_used: analysis.summary.index_not_used,
        data: &analysis.data,
        summary: &analysis.summary,
        format: AiOutputFormat::Toon,
    };
    println!("{}", reporter.render(&analysis.findings, &analysis.data));
}

pub fn print_ai_json(analysis: &AnalysisResult, config: &Config) {
    let reporter = AiReporter {
        config,
        coverage_mode: analysis.summary.coverage_mode(),
        index_not_used: analysis.summary.index_not_used,
        data: &analysis.data,
        summary: &analysis.summary,
        format: AiOutputFormat::Json,
    };
    println!("{}", reporter.render(&analysis.findings, &analysis.data));
}
