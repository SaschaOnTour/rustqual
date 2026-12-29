//! JSON `functions` section builder. Reads from typed `FunctionRecord`
//! state plus `IospFinding` violation locations.

use std::collections::BTreeMap;

use super::super::json_types::{
    JsonComplexity, JsonComplexityFinding, JsonFile, JsonFunction, JsonHotspot, JsonLimits,
    JsonMagicNumber,
};
use crate::domain::analysis_data::{
    ComplexityMetricsRecord, FileRecord, FunctionClassification, FunctionRecord,
};
use crate::domain::findings::{ComplexityFinding, IospFinding};

/// One entry per open complexity finding: the measures of a function are in
/// `functions`, but only here is it said which limit each one exceeds.
pub(super) fn build_complexity_findings(
    findings: &[ComplexityFinding],
) -> Vec<JsonComplexityFinding> {
    findings
        .iter()
        .map(|f| JsonComplexityFinding {
            file: f.common.file.clone(),
            line: f.common.line,
            message: f.common.message.clone(),
            function: f.function.clone(),
            function_line: f.function_at.line,
            function_column: f.function_at.column + 1,
            kind: f.kind.meta().ai_category,
            value: f.metric_value,
            max: f.threshold,
        })
        .collect()
}

pub(super) fn build_files(files: &[FileRecord]) -> Vec<JsonFile> {
    files
        .iter()
        .map(|f| JsonFile {
            file: f.file.clone(),
            production_lines: f.production_lines,
            length_limit: f.length_limit,
            nearly_full: f.nearly_full,
        })
        .collect()
}

pub(super) fn build_functions(
    functions: &[FunctionRecord],
    iosp_findings: &[IospFinding],
) -> Vec<JsonFunction> {
    functions
        .iter()
        .map(|f| {
            let (logic, calls) = violation_locations(f, iosp_findings);
            JsonFunction {
                name: f.name.clone(),
                qualified_name: f.qualified_name.clone(),
                file: f.file.clone(),
                line: f.line,
                column: f.column + 1,
                parent_type: f.parent_type.clone(),
                classification: classification_str(f.classification).to_string(),
                severity: f.severity.clone(),
                suppressed: if f.iosp_suppressed { Some(true) } else { None },
                logic,
                calls,
                complexity: f.complexity.as_ref().map(json_complexity),
                parameter_count: f.parameter_count,
                limits: JsonLimits {
                    function_lines: f.limits.function_lines,
                    cognitive_complexity: f.limits.cognitive,
                    cyclomatic_complexity: f.limits.cyclomatic,
                    max_nesting: f.limits.nesting,
                    parameter_count: f.limits.parameters,
                },
                is_trait_impl: f.is_trait_impl,
                effort_score: f.effort_score,
            }
        })
        .collect()
}

pub(crate) fn classification_str(c: FunctionClassification) -> &'static str {
    match c {
        FunctionClassification::Integration => "integration",
        FunctionClassification::Operation => "operation",
        FunctionClassification::Trivial => "trivial",
        FunctionClassification::Violation => "violation",
    }
}

#[allow(clippy::type_complexity)]
fn violation_locations(
    f: &FunctionRecord,
    iosp_findings: &[IospFinding],
) -> (Vec<BTreeMap<String, String>>, Vec<BTreeMap<String, String>>) {
    let place = f.place();
    let matching = iosp_findings
        .iter()
        .find(|finding| finding.function_at == place);
    let Some(m) = matching else {
        return (vec![], vec![]);
    };
    let logic = m
        .logic_locations
        .iter()
        .map(|l| {
            let mut entry = BTreeMap::new();
            entry.insert("kind".into(), l.kind.clone());
            entry.insert("line".into(), l.line.to_string());
            entry
        })
        .collect();
    let calls = m
        .call_locations
        .iter()
        .map(|c| {
            let mut entry = BTreeMap::new();
            entry.insert("name".into(), c.name.clone());
            entry.insert("line".into(), c.line.to_string());
            entry
        })
        .collect();
    (logic, calls)
}

/// A function's measured values as `json` shows them.
/// Operation: field-by-field conversion.
fn json_complexity(c: &ComplexityMetricsRecord) -> JsonComplexity {
    JsonComplexity {
        logic_count: c.logic_count,
        call_count: c.call_count,
        max_nesting: c.max_nesting,
        cognitive_complexity: c.cognitive_complexity,
        cyclomatic_complexity: c.cyclomatic_complexity,
        function_lines: c.function_lines,
        unsafe_blocks: c.unsafe_blocks,
        unwrap_count: c.unwrap_count,
        expect_count: c.expect_count,
        panic_count: c.panic_count,
        todo_count: c.todo_count,
        hotspots: c
            .hotspots
            .iter()
            .map(|h| JsonHotspot {
                line: h.line,
                nesting_depth: h.nesting_depth,
                construct: h.construct.clone(),
            })
            .collect(),
        magic_numbers: c
            .magic_numbers
            .iter()
            .map(|m| JsonMagicNumber {
                line: m.line,
                value: m.value.clone(),
            })
            .collect(),
    }
}
