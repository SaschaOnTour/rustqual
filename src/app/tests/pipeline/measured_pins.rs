//! The marker check reads the limits the values are shown against: a pin at
//! the value of each finding excuses it and is not stale, a pin far above it
//! is too loose.
use super::measured_values::{run, tight, CODE};
use crate::domain::analysis_data::FunctionLimits;
use crate::domain::findings::OrphanKind;
use crate::report::AnalysisResult;

fn pinned(target: &str, value: usize) -> String {
    format!("// qual:allow({target}={value}) reason: \"pinned\"")
}

/// Every finding-kind over its limit in `result`, with its target, value and
/// the line its marker goes above (0 for the file).
fn over_limits(result: &AnalysisResult) -> Vec<(&'static str, usize, usize)> {
    let mut over = Vec::new();
    for f in result.data.functions.iter().rev() {
        let (m, l) = (f.complexity.as_ref().unwrap(), &f.limits);
        let metrics = [
            (
                "complexity, max_cognitive",
                m.cognitive_complexity,
                l.cognitive,
            ),
            (
                "complexity, max_cyclomatic",
                m.cyclomatic_complexity,
                l.cyclomatic,
            ),
            ("complexity, max_nesting_depth", m.max_nesting, l.nesting),
            (
                "complexity, max_function_lines",
                m.function_lines,
                l.function_lines,
            ),
            ("srp, max_parameters", f.parameter_count, l.parameters),
        ];
        let line = f.line - 1;
        let over_its_limit = metrics
            .into_iter()
            .filter(|&(_, v, l)| FunctionLimits::over(l, v));
        over.extend(over_its_limit.map(|(target, value, _)| (target, value, line)));
    }
    let file = &result.data.files[0];
    if file.production_lines > file.length_limit {
        over.push(("srp, file_length", file.production_lines, 0));
    }
    over
}

/// `CODE` with a marker for each of `over`, pinned at `pin(value)`. The
/// lines run from the bottom up, so an insertion moves no later one.
fn marked(over: &[(&str, usize, usize)], pin: fn(usize) -> usize) -> String {
    let mut lines: Vec<String> = CODE.lines().map(str::to_string).collect();
    for &(target, value, line) in over {
        lines.insert(line, pinned(target, pin(value)));
    }
    lines.join("\n") + "\n"
}

#[test]
fn a_pin_at_the_shown_value_is_neither_stale_nor_too_loose() {
    let config = tight();
    let over = over_limits(&run(&config, &[("src/lib.rs", CODE)]));
    assert!(
        over.len() >= 7,
        "the fixture is over several limits: {over:?}"
    );
    let exact = run(&config, &[("src/lib.rs", &marked(&over, |value| value))]);
    let orphans = &exact.findings.orphan_suppressions;
    assert!(orphans.is_empty(), "{orphans:?}");
    assert!(exact.findings.complexity.is_empty());
    assert!(exact.findings.srp.iter().all(|f| f.common.suppressed));
    let loose = run(
        &config,
        &[("src/lib.rs", &marked(&over, |value| value * 2 + 5))],
    );
    let orphans = loose.findings.orphan_suppressions.iter();
    let too_loose = orphans.filter(|o| o.kind == OrphanKind::PinTooLoose);
    assert_eq!(too_loose.count(), over.len());
}
