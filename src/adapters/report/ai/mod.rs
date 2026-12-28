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

use crate::adapters::report::finding_owner::Owners;
use crate::config::Config;
use crate::domain::analysis_data::{FileRecord, FunctionRecord, ModuleCouplingRecord};
use crate::domain::findings::{
    ArchitectureFinding, ComplexityFinding, CouplingFinding, DryFinding, IospFinding,
    OrphanSuppression, SrpFinding, TqFinding,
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
                function_name: Owners::new(&self.data.functions).of_dry(f),
                finding: f.clone(),
            })
            .collect()
    }

    fn build_srp(&self, findings: &[SrpFinding]) -> Vec<AiSrpRow> {
        findings
            .iter()
            .filter(|f| !f.common.suppressed)
            .map(|f| AiSrpRow {
                function_name: Owners::new(&self.data.functions).of_srp(f),
                finding: f.clone(),
            })
            .collect()
    }

    fn build_coupling(&self, findings: &[CouplingFinding]) -> Vec<AiCouplingRow> {
        findings
            .iter()
            .filter(|f| !f.common.suppressed)
            .map(|f| AiCouplingRow {
                function_name: Owners::new(&self.data.functions).of_coupling(f),
                finding: f.clone(),
            })
            .collect()
    }

    fn build_test_quality(&self, findings: &[TqFinding]) -> Vec<AiTqRow> {
        let owners = Owners::new(&self.data.functions);
        findings
            .iter()
            .filter(|f| !f.common.suppressed)
            .map(|f| AiTqRow {
                function_name: owners.of_tq(f),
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
