//! Config-gated predicates mirroring `apply_extended_warnings`.
//!
//! These helpers tell the orphan checker which suppression-targets a
//! function's raw complexity metrics trip under the active config — needed
//! because a `// qual:allow(complexity, …)` marker clears the `*_warning`
//! flags on the `FunctionAnalysis` before the orphan pass sees it. Reading
//! raw metrics + config lets us recognize those markers as non-orphan, and
//! lets the too-loose-pin check compare a pin against the actual value.

use crate::adapters::analyzers::iosp::{ComplexityMetrics, FunctionAnalysis};
use crate::config::sections::ComplexityConfig;
use crate::domain::analysis_data::FunctionLimits;

/// The complexity suppression-targets a function trips under the active
/// config, each paired with its raw value (`None` for the boolean targets
/// `unsafe` / `error_handling`). Drives orphan target-matching and the
/// too-loose-pin check: a `allow(complexity, max_cognitive=…)` marker is
/// non-stale only when `max_cognitive` is in this list, and its pin is
/// judged against the paired value. Magic numbers are handled separately
/// (per-occurrence lines), not here.
/// Operation: per-aspect threshold checks collecting (target, value) pairs.
pub(super) fn triggered_targets(
    f: &FunctionAnalysis,
    c: &ComplexityMetrics,
    cx: &ComplexityConfig,
    limits: &FunctionLimits,
) -> Vec<(&'static str, Option<f64>)> {
    let over = FunctionLimits::over;
    let metrics = [
        ("max_cognitive", c.cognitive_complexity, limits.cognitive),
        ("max_cyclomatic", c.cyclomatic_complexity, limits.cyclomatic),
        ("max_nesting_depth", c.max_nesting, limits.nesting),
        (
            "max_function_lines",
            c.function_lines,
            limits.function_lines,
        ),
    ];
    let mut out: Vec<(&'static str, Option<f64>)> = metrics
        .into_iter()
        .filter(|&(_, value, limit)| over(limit, value))
        .map(|(target, value, _)| (target, Some(value as f64)))
        .collect();
    if exceeds_unsafe(c, cx) {
        out.push(("unsafe", None));
    }
    if exceeds_error_handling(f, c, cx) {
        out.push(("error_handling", None));
    }
    out
}

/// True if unsafe detection is enabled and the function contains at
/// least one unsafe block.
/// Operation: comparison logic.
fn exceeds_unsafe(c: &ComplexityMetrics, cx: &ComplexityConfig) -> bool {
    cx.detect_unsafe && c.unsafe_blocks > 0
}

/// True if error-handling detection is enabled and the (production)
/// function uses any of unwrap/panic/todo/(expect unless allowed).
/// Operation: comparison logic.
fn exceeds_error_handling(
    f: &FunctionAnalysis,
    c: &ComplexityMetrics,
    cx: &ComplexityConfig,
) -> bool {
    if !cx.detect_error_handling || f.is_test {
        return false;
    }
    let expect_threshold = if cx.allow_expect { 0 } else { 1 };
    c.unwrap_count + c.panic_count + c.todo_count + c.expect_count.min(expect_threshold) > 0
}
