//! What a coverage report contributes: the seeded tested set and which
//! findings the report actually answered.

use std::collections::{HashMap, HashSet};

use super::make_declared;
use crate::adapters::analyzers::dry::dead_code::DeadCodeWarning;
use crate::adapters::analyzers::tq::untested::*;
use crate::adapters::analyzers::tq::TqWarningKind;

/// `name` declared on its own line, as `make_declared` has it otherwise.
fn declared_at(
    name: &str,
    line: usize,
) -> crate::adapters::shared::declared_function::DeclaredFunction {
    let mut f = make_declared(name, false);
    f.line = line;
    f
}

/// Runs by place, as `runs_by_place` gives them: (line, hits) in `lib.rs`.
fn runs(list: &[(usize, u64)]) -> HashMap<(String, usize, usize), u64> {
    list.iter()
        .map(|(line, hits)| (("lib.rs".to_string(), *line, 0), *hits))
        .collect()
}

#[test]
fn coverage_seeds_the_tested_set() {
    // A run of the function says a test ran it. That is measurement, not
    // inference — it settles the cases the call graph cannot follow (a macro it
    // does not expand, a trait object, generated code) without any heuristic.
    let declared = [declared_at("ran", 1), declared_at("never", 2)];
    let seeded =
        crate::adapters::analyzers::tq::executed_under_test(&declared, &runs(&[(1, 3), (2, 0)]));
    assert!(seeded.contains("ran()"), "{seeded:?}");
    assert!(
        !seeded.iter().any(|k| k.starts_with("never")),
        "a recorded-but-never-executed function is not tested: {seeded:?}"
    );
    assert!(
        crate::adapters::analyzers::tq::executed_under_test(&declared, &HashMap::new()).is_empty(),
        "no report, no change to the call-graph answer"
    );
}

#[test]
fn a_finding_says_whether_the_report_covered_that_function() {
    // The whole point of asking per finding: one positive hit somewhere is no
    // evidence about a function the report never names. `target` is absent from
    // the report, `seen` is in it with no execution — the first was answered by
    // the call graph, the second by measurement, and a global "a report was
    // read" would have called both measured.
    let declared = [declared_at("target", 1), declared_at("seen", 2)];
    let prod_calls: HashSet<String> = ["target".to_string(), "seen".to_string()]
        .into_iter()
        .collect();
    let out = detect_untested_functions(
        &declared,
        &prod_calls,
        &HashSet::new(),
        &[] as &[DeadCodeWarning],
        &runs(&[(2, 0), (9, 1)]),
    );
    let evidence = |name: &str| {
        out.iter()
            .find(|w| w.function_name == name)
            .map(|w| w.kind.clone())
    };
    assert_eq!(
        evidence("target"),
        Some(TqWarningKind::Untested { measured: false }),
        "{out:?}"
    );
    assert_eq!(
        evidence("seen"),
        Some(TqWarningKind::Untested { measured: true }),
        "{out:?}"
    );
}

#[test]
fn a_function_the_report_saw_run_is_not_untested() {
    // The call graph may not follow its caller (a trait object, a macro);
    // the run settles it.
    let declared = [declared_at("ran", 1)];
    let prod_calls: HashSet<String> = ["ran".to_string()].into_iter().collect();
    let out = detect_untested_functions(
        &declared,
        &prod_calls,
        &HashSet::new(),
        &[] as &[DeadCodeWarning],
        &runs(&[(1, 3)]),
    );
    assert!(out.is_empty(), "{out:?}");
}
