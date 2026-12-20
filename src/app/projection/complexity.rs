//! Complexity-dimension projection: per-function warning flags →
//! typed `Vec<ComplexityFinding>`. Multiple flags per function produce
//! multiple findings; magic numbers produce one finding per occurrence.

use crate::adapters::analyzers::iosp::{ComplexityMetrics, FunctionAnalysis};
use crate::config::Config;
use crate::domain::findings::{ComplexityFinding, ComplexityFindingKind};
use crate::domain::{Finding, Severity};

const SEV: Severity = Severity::Medium;

/// Project Complexity warnings (cognitive, cyclomatic, nesting, length,
/// magic-number, unsafe, error-handling) into typed ComplexityFinding
/// entries. Functions with `complexity_suppressed = true` are skipped
/// (they wouldn't carry warning flags either way, but the guard makes
/// the contract explicit).
pub(crate) fn project_complexity(
    results: &[FunctionAnalysis],
    config: &Config,
) -> Vec<ComplexityFinding> {
    let mut out = Vec::new();
    for f in results {
        if f.complexity_suppressed {
            continue;
        }
        push_threshold_findings(&mut out, f, config);
        push_magic_number_findings(&mut out, f);
    }
    out
}

fn push_threshold_findings(
    out: &mut Vec<ComplexityFinding>,
    f: &FunctionAnalysis,
    config: &Config,
) {
    let metrics = f.complexity.as_ref();
    let cx = &config.complexity;
    let specs = [
        (
            f.cognitive_warning,
            ComplexityFindingKind::Cognitive,
            metrics.map_or(0, |m| m.cognitive_complexity),
            cx.max_cognitive,
        ),
        (
            f.cyclomatic_warning,
            ComplexityFindingKind::Cyclomatic,
            metrics.map_or(0, |m| m.cyclomatic_complexity),
            cx.max_cyclomatic,
        ),
        (
            f.nesting_depth_warning,
            ComplexityFindingKind::NestingDepth,
            metrics.map_or(0, |m| m.max_nesting),
            cx.max_nesting_depth,
        ),
        (
            f.function_length_warning,
            ComplexityFindingKind::FunctionLength,
            metrics.map_or(0, |m| m.function_lines),
            cx.max_function_lines,
        ),
        (
            f.unsafe_warning,
            ComplexityFindingKind::Unsafe,
            metrics.map_or(0, |m| m.unsafe_blocks),
            0,
        ),
        (
            f.error_handling_warning,
            ComplexityFindingKind::ErrorHandling,
            metrics.map_or(0, error_handling_count),
            0,
        ),
    ];
    for spec in specs {
        push_metric_threshold(out, f, spec);
    }
}

/// One metric's threshold-finding spec: `(flag, kind, metric_value,
/// threshold_value)`. A tuple (not a struct) keeps this uniform
/// per-metric data table clear of BP-009 (same-type struct-update boilerplate).
type MetricThreshold = (bool, ComplexityFindingKind, usize, usize);

fn push_metric_threshold(
    out: &mut Vec<ComplexityFinding>,
    f: &FunctionAnalysis,
    spec: MetricThreshold,
) {
    let (flag, kind, metric_value, threshold_value) = spec;
    if flag {
        out.push(threshold(f, kind, metric_value, threshold_value));
    }
}

fn error_handling_count(m: &ComplexityMetrics) -> usize {
    m.unwrap_count + m.expect_count + m.panic_count + m.todo_count
}

fn push_magic_number_findings(out: &mut Vec<ComplexityFinding>, f: &FunctionAnalysis) {
    if !f.magic_number_warning {
        return;
    }
    let Some(metrics) = f.complexity.as_ref() else {
        return;
    };
    let meta = ComplexityFindingKind::MagicNumber.meta();
    metrics.magic_numbers.iter().for_each(|mn| {
        out.push(ComplexityFinding {
            common: Finding {
                file: f.file.clone(),
                line: mn.line,
                column: 0,
                rule_id: meta.rule_id.into(),
                message: format!("{} {} in {}", meta.description, mn.value, f.qualified_name),
                severity: SEV,
                suppressed: f.suppressed,
            },
            kind: ComplexityFindingKind::MagicNumber,
            metric_value: 1,
            threshold: 0,
        });
    });
}

fn threshold(
    f: &FunctionAnalysis,
    kind: ComplexityFindingKind,
    metric_value: usize,
    threshold: usize,
) -> ComplexityFinding {
    let meta = kind.meta();
    ComplexityFinding {
        common: Finding {
            file: f.file.clone(),
            line: f.line,
            column: 0,
            rule_id: meta.rule_id.into(),
            message: format!(
                "{} {metric_value} in {}",
                meta.description, f.qualified_name
            ),
            severity: SEV,
            suppressed: f.suppressed,
        },
        kind,
        metric_value,
        threshold,
    }
}
