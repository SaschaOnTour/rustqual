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
/// entries. A finding is never suppressed: a warning flag is set only where
/// no marker excuses it, and `qual:allow(iosp)` excuses no complexity finding.
pub(crate) fn project_complexity(
    results: &[FunctionAnalysis],
    config: &Config,
) -> Vec<ComplexityFinding> {
    let mut out = Vec::new();
    for f in results {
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
    let limits = crate::app::limits::function_limits(f, config);
    let limit = |l: Option<usize>| l.unwrap_or_default();
    let errors = |m: &ComplexityMetrics| error_handling_count(m, cx.allow_expect);
    let specs = [
        (
            f.cognitive_warning,
            ComplexityFindingKind::Cognitive,
            metrics.map_or(0, |m| m.cognitive_complexity),
            limit(limits.cognitive),
        ),
        (
            f.cyclomatic_warning,
            ComplexityFindingKind::Cyclomatic,
            metrics.map_or(0, |m| m.cyclomatic_complexity),
            limit(limits.cyclomatic),
        ),
        (
            f.nesting_depth_warning,
            ComplexityFindingKind::NestingDepth,
            metrics.map_or(0, |m| m.max_nesting),
            limit(limits.nesting),
        ),
        (
            f.function_length_warning,
            ComplexityFindingKind::FunctionLength,
            metrics.map_or(0, |m| m.function_lines),
            limit(limits.function_lines),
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
            metrics.map_or(0, errors),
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

/// The calls the error-handling check reports: an allowed `expect` is none.
fn error_handling_count(m: &ComplexityMetrics, allow_expect: bool) -> usize {
    let expect = if allow_expect { 0 } else { m.expect_count };
    m.unwrap_count + expect + m.panic_count + m.todo_count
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
            function_at: f.place(),
            common: Finding {
                file: f.file.clone(),
                line: mn.line,
                column: None,
                rule_id: meta.rule_id.into(),
                message: format!("{} {} in {}", meta.description, mn.value, f.qualified_name),
                severity: SEV,
                suppressed: false,
            },
            function: f.qualified_name.clone(),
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
        function_at: f.place(),
        common: Finding {
            file: f.file.clone(),
            line: f.line,
            column: Some(f.column),
            rule_id: meta.rule_id.into(),
            message: format!(
                "{} {metric_value} in {}",
                meta.description, f.qualified_name
            ),
            severity: SEV,
            suppressed: false,
        },
        function: f.qualified_name.clone(),
        kind,
        metric_value,
        threshold,
    }
}
