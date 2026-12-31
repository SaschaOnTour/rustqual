//! What `json` shows besides the findings, as flat rows for the formats that
//! carry it in their own shape (`ai`, `ai-json`, `sarif`): every function
//! with its measured values and their limits, every file's length, and the
//! coupling of every module. One row per record, so TOON writes each section
//! as a table.

use serde_json::{json, Value};

use crate::domain::analysis_data::{FileRecord, FunctionRecord, ModuleCouplingRecord};

pub(crate) fn function_rows(functions: &[FunctionRecord]) -> Vec<Value> {
    functions
        .iter()
        .map(|f| {
            let m = f.complexity.as_ref();
            let value =
                |read: fn(&crate::domain::analysis_data::ComplexityMetricsRecord) -> usize| {
                    m.map(read)
                };
            let l = &f.limits;
            json!({
                "fn": f.qualified_name,
                "file": f.file,
                "line": f.line,
                "column": f.column + 1,
                "class": crate::adapters::report::json::classification_str(f.classification),
                "iosp_allowed": f.iosp_suppressed,
                "lines": value(|m| m.function_lines),
                "lines_max": l.function_lines,
                "cognitive": value(|m| m.cognitive_complexity),
                "cognitive_max": l.cognitive,
                "cyclomatic": value(|m| m.cyclomatic_complexity),
                "cyclomatic_max": l.cyclomatic,
                "nesting": value(|m| m.max_nesting),
                "nesting_max": l.nesting,
                "params": f.parameter_count,
                "params_max": l.parameters,
            })
        })
        .collect()
}

pub(crate) fn file_rows(files: &[FileRecord]) -> Vec<Value> {
    files
        .iter()
        .map(|f| {
            json!({
                "file": f.file,
                "lines": f.production_lines,
                "lines_max": f.length_limit,
                "nearly_full": f.nearly_full,
            })
        })
        .collect()
}

pub(crate) fn module_rows(modules: &[ModuleCouplingRecord]) -> Vec<Value> {
    modules
        .iter()
        .map(|m| {
            json!({
                "module": m.module_name,
                "incoming": m.afferent,
                "outgoing": m.efferent,
                "instability": m.instability,
            })
        })
        .collect()
}

/// A value with the limit it is measured against, `7/47`, or the value alone
/// where no limit applies: the form the text formats show it in.
pub(crate) fn against(value: usize, limit: Option<usize>) -> String {
    match limit {
        Some(limit) => format!("{value}/{limit}"),
        None => value.to_string(),
    }
}

/// What `f` measures against its limits, `lines 7/47, cognitive 1/13, …`:
/// the one form the text formats show a function's values in.
pub(crate) fn measured_line(f: &FunctionRecord) -> String {
    let m = f.complexity.as_ref();
    let value = |read: fn(&crate::domain::analysis_data::ComplexityMetricsRecord) -> usize| {
        m.map_or(0, read)
    };
    let l = &f.limits;
    format!(
        "lines {}, cognitive {}, cyclomatic {}, nesting {}, params {}",
        against(value(|m| m.function_lines), l.function_lines),
        against(value(|m| m.cognitive_complexity), l.cognitive),
        against(value(|m| m.cyclomatic_complexity), l.cyclomatic),
        against(value(|m| m.max_nesting), l.nesting),
        against(f.parameter_count, l.parameters),
    )
}

/// The note for a nearly full file, the same words in every format that
/// writes it as a sentence.
pub(crate) fn nearly_full_note(f: &FileRecord) -> String {
    format!(
        "{} is nearly full: {} lines; new code belongs in a file of its own",
        f.file,
        against(f.production_lines, Some(f.length_limit)),
    )
}
