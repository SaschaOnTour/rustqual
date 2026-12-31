//! SARIF v2.1.0 reporter for GitHub Code Scanning integration.
//!
//! `SarifReporter` implements `ReporterImpl` over typed Findings.
//! Each per-dim `build_*` projects findings into typed `SarifResultRow`
//! views (rule_id + severity + message + location). `publish` flattens
//! the rows, appends orphan-suppression and suppression-ratio rows,
//! converts everything to SARIF JSON, and serialises.

mod rules;

use rules::{complexity_rule, coupling_rule, dry_rule, sarif_rules, srp_rule, tq_rule};
use serde_json::{json, Value};

use crate::adapters::report::measured_rows::{file_rows, function_rows};
use crate::domain::analysis_data::{FileRecord, FunctionRecord, ModuleCouplingRecord};
use crate::domain::findings::{
    ArchitectureFinding, ComplexityFinding, CouplingFinding, DryFinding, IospFinding, OrphanKind,
    OrphanSuppression, SrpFinding, TqFinding,
};
use crate::ports::reporter::{ReporterImpl, Snapshot};
use crate::ports::Reporter;
use crate::report::{AnalysisResult, Summary, INDEX_NOT_USED};

/// One SARIF result, structured. Holds the borrowed finding plus the
/// SARIF-specific `rule_id` mapping; converted to a SARIF JSON Value
/// in `publish`.
pub struct SarifResultRow {
    pub(crate) rule_id: String,
    pub(crate) finding: crate::domain::Finding,
}

/// SARIF reporter. Holds the borrowed `Summary` for the
/// suppression-ratio result row; orphan rows flow through the trait
/// via `build_orphans` → `Snapshot::orphans` → `publish`.
pub struct SarifReporter<'a> {
    pub(crate) summary: &'a Summary,
}

impl<'a> ReporterImpl for SarifReporter<'a> {
    type Output = String;

    type IospView = Vec<SarifResultRow>;
    type ComplexityView = Vec<SarifResultRow>;
    type DryView = Vec<SarifResultRow>;
    type SrpView = Vec<SarifResultRow>;
    type CouplingView = Vec<SarifResultRow>;
    type TestQualityView = Vec<SarifResultRow>;
    type ArchitectureView = Vec<SarifResultRow>;
    type OrphanView = Vec<Value>;
    type IospDataView = ();
    type ComplexityDataView = Vec<Value>;
    type CouplingDataView = ();
    type FilesDataView = Vec<Value>;

    fn build_iosp(&self, findings: &[IospFinding]) -> Vec<SarifResultRow> {
        findings
            .iter()
            .filter(|f| !f.common.suppressed)
            .map(|f| row_from_common(&f.common, &f.common.rule_id))
            .collect()
    }

    fn build_complexity(&self, findings: &[ComplexityFinding]) -> Vec<SarifResultRow> {
        findings
            .iter()
            .filter(|f| !f.common.suppressed)
            .map(|f| row_from_common(&f.common, complexity_rule(f.kind)))
            .collect()
    }

    fn build_dry(&self, findings: &[DryFinding]) -> Vec<SarifResultRow> {
        findings
            .iter()
            .filter(|f| !f.common.suppressed)
            .map(|f| row_from_common(&f.common, dry_rule(f)))
            .collect()
    }

    fn build_srp(&self, findings: &[SrpFinding]) -> Vec<SarifResultRow> {
        findings
            .iter()
            .filter(|f| !f.common.suppressed)
            .map(|f| row_from_common(&f.common, srp_rule(f)))
            .collect()
    }

    fn build_coupling(&self, findings: &[CouplingFinding]) -> Vec<SarifResultRow> {
        findings
            .iter()
            .filter(|f| !f.common.suppressed)
            .map(|f| row_from_common(&f.common, coupling_rule(f)))
            .collect()
    }

    fn build_test_quality(&self, findings: &[TqFinding]) -> Vec<SarifResultRow> {
        findings
            .iter()
            .filter(|f| !f.common.suppressed)
            .map(|f| row_from_common(&f.common, tq_rule(&f.kind)))
            .collect()
    }

    fn build_architecture(&self, findings: &[ArchitectureFinding]) -> Vec<SarifResultRow> {
        findings
            .iter()
            .filter(|f| !f.common.suppressed)
            .map(|f| row_from_common(&f.common, &f.common.rule_id))
            .collect()
    }

    fn build_orphans(&self, suppressions: &[OrphanSuppression]) -> Vec<Value> {
        orphan_suppression_results(suppressions)
    }
    fn build_iosp_data(&self, _: &[FunctionRecord]) {}
    fn build_complexity_data(&self, functions: &[FunctionRecord]) -> Vec<Value> {
        function_rows(functions)
    }

    fn build_files_data(&self, files: &[FileRecord]) -> Vec<Value> {
        file_rows(files)
    }

    fn build_coupling_data(&self, _: &[ModuleCouplingRecord]) {}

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
            coupling_data: (),
            files_data,
        } = snapshot;
        let chunks = [
            iosp,
            complexity,
            dry,
            srp,
            coupling,
            test_quality,
            architecture,
        ];
        let total_rows: usize = chunks.iter().map(|c| c.len()).sum();
        let mut all_rows: Vec<SarifResultRow> = Vec::with_capacity(total_rows);
        for chunk in chunks {
            all_rows.extend(chunk);
        }
        let rules = build_rules_for(&all_rows);
        let cap = all_rows.len() + orphans.len() + 1;
        let mut sarif_results: Vec<Value> = Vec::with_capacity(cap);
        sarif_results.extend(all_rows.into_iter().map(row_to_sarif_value));
        sarif_results.extend(orphans);
        sarif_results.extend(suppression_ratio_result(self.summary));
        let envelope = envelope(
            rules,
            invocation(self.summary),
            sarif_results,
            (complexity_data, files_data),
        );
        serde_json::to_string_pretty(&envelope)
            .unwrap_or_else(|e| format!("{{\"error\":\"SARIF serialization failed: {e}\"}}"))
    }
}

/// The SARIF log around the results: one run with its tool, invocation and
/// the measured values of every function and file.
/// Operation: building the JSON object.
fn envelope(
    rules: Vec<Value>,
    invocation: Value,
    results: Vec<Value>,
    (functions, files): (Vec<Value>, Vec<Value>),
) -> Value {
    json!({
            "$schema": "https://raw.githubusercontent.com/oasis-tcs/sarif-spec/main/sarif-2.1/schema/sarif-schema-2.1.0.json",
            "version": "2.1.0",
            "runs": [{
                "tool": {
                    "driver": {
                        "name": "rustqual",
                        "informationUri": "https://github.com/SaschaOnTour/rustqual",
                        "rules": rules,
                    }
                },
                "invocations": [invocation],
                // rustqual counts columns in characters, which SARIF calls
                // Unicode code points (its default is UTF-16 code units).
                "columnKind": "unicodeCodePoints",
                "results": results,
                // What every function and file measures against its limit,
                // also below it, as `json` shows it: a SARIF consumer that
                // only reads results ignores this bag.
                "properties": {
                    "functions": functions,
                    "files": files,
                },
            }]
    })
}

/// Build the rules array: static catalogue + any rule_ids actually
/// emitted that are not in the catalogue (dynamic Architecture sub-IDs
/// like `architecture/pattern/forbid_x` or unknown structural codes).
/// SARIF Code Scanning ignores results whose ruleId is not present in
/// the rules table — this guarantees every emitted ruleId is covered.
fn build_rules_for(rows: &[SarifResultRow]) -> Vec<Value> {
    let mut rules = sarif_rules();
    let mut registered: std::collections::HashSet<String> = rules
        .iter()
        .filter_map(|v| v["id"].as_str().map(|s| s.to_string()))
        .collect();
    for row in rows {
        if registered.insert(row.rule_id.clone()) {
            rules.push(json!({
                "id": row.rule_id,
                "shortDescription": { "text": row.rule_id.clone() }
            }));
        }
    }
    rules
}

// ── Row construction ────────────────────────────────────────────────

fn row_from_common(common: &crate::domain::Finding, rule_id: &str) -> SarifResultRow {
    SarifResultRow {
        rule_id: rule_id.to_string(),
        finding: common.clone(),
    }
}

/// Where in its file a result stands: its line, and its column where it
/// has one, counted in Unicode code points as the run declares.
/// Operation: building the region object.
fn region(finding: &crate::domain::Finding) -> Value {
    match finding.shown_column() {
        Some(column) => json!({ "startLine": finding.line, "startColumn": column }),
        None => json!({ "startLine": finding.line }),
    }
}

fn row_to_sarif_value(r: SarifResultRow) -> Value {
    let level = r.finding.severity.levels().sarif;
    if r.finding.file.is_empty() {
        json!({
            "ruleId": r.rule_id,
            "level": level,
            "message": { "text": r.finding.message },
            "locations": []
        })
    } else {
        json!({
            "ruleId": r.rule_id,
            "level": level,
            "message": { "text": r.finding.message },
            "locations": [{
                "physicalLocation": {
                    "artifactLocation": { "uri": r.finding.file },
                    "region": region(&r.finding)
                }
            }]
        })
    }
}

// ── Orphan + suppression-ratio rows (extra results, not findings) ───

fn orphan_suppression_results(orphans: &[OrphanSuppression]) -> Vec<Value> {
    orphans
        .iter()
        .map(|w| {
            let dims: String = if w.dimensions.is_empty() {
                "all dims (wildcard)".to_string()
            } else {
                w.dimensions
                    .iter()
                    .map(|d| format!("{d}"))
                    .collect::<Vec<_>>()
                    .join(",")
            };
            let spec = w.marker_spec(&dims);
            let message = match w.kind {
                OrphanKind::Stale => match &w.reason {
                    Some(r) => {
                        format!("Stale {spec} marker — no finding in window. Reason was: {r}")
                    }
                    None => {
                        format!("Stale {spec} marker — no finding in window.")
                    }
                },
                OrphanKind::PinTooLoose => format!(
                    "Too-loose {spec} pin — {}",
                    w.reason
                        .as_deref()
                        .unwrap_or("tighten the pin or remove it")
                ),
            };
            json!({
                "ruleId": "ORPHAN-001",
                "level": "warning",
                "message": { "text": message },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": w.file },
                        "region": { "startLine": w.line }
                    }
                }]
            })
        })
        .collect()
}

/// How the run itself went, which is no finding about the code.
/// Operation: one condition, no own calls.
fn invocation(summary: &Summary) -> Value {
    let said = summary
        .index_not_used
        .then(|| json!({ "level": "warning", "message": { "text": INDEX_NOT_USED } }));
    let said: Vec<Value> = said.into_iter().collect();
    json!({ "executionSuccessful": true, "toolExecutionNotifications": said })
}

fn suppression_ratio_result(summary: &Summary) -> Vec<Value> {
    if !summary.suppression_ratio_exceeded {
        return vec![];
    }
    vec![json!({
        "ruleId": "SUP-001",
        "level": "note",
        "message": {
            "text": format!(
                "Suppression ratio exceeded: {} suppressions (qual:allow + #[allow]) of {} functions",
                summary.all_suppressions, summary.total,
            )
        },
        "locations": []
    })]
}

// ── Public entry points ─────────────────────────────────────────────

/// Print results in SARIF v2.1.0 format for GitHub Code Scanning integration.
pub fn print_sarif(analysis: &AnalysisResult) {
    println!("{}", build_sarif_string(analysis));
}

/// Build the SARIF v2.1.0 JSON string from an analysis result.
pub fn build_sarif_string(analysis: &AnalysisResult) -> String {
    let reporter = SarifReporter {
        summary: &analysis.summary,
    };
    reporter.render(&analysis.findings, &analysis.data)
}

// qual:test_helper
/// Build the SARIF v2.1.0 JSON value from an analysis result.
/// Convenience wrapper for tests; production callers use
/// `build_sarif_string` or `print_sarif`.
/// Only the tests construct or read this; rustc's lint sees a production
/// build that never touches it. rustqual still judges it — `cfg_attr` is
/// invisible to `dead_code_level`, deliberately, so the day the last test
/// goes it surfaces as DRY-002/DRY-006 rather than staying silent.
#[cfg_attr(not(test), allow(dead_code))]
pub fn build_sarif_value(analysis: &AnalysisResult) -> Value {
    serde_json::from_str(&build_sarif_string(analysis))
        .unwrap_or_else(|e| json!({ "error": format!("SARIF parse failed: {e}") }))
}

#[cfg(test)]
mod tests;
