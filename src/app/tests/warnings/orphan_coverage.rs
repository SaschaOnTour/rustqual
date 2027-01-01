//! Markers for coverage findings and what the report measured.

use super::orphan_target_helpers::*;
use crate::findings::Dimension;

/// A marker for a coverage finding is judged only where it reaches a
/// function the report measured: elsewhere (another line, another file, no
/// report) nothing could have found the finding it excuses.
#[test]
fn a_coverage_marker_is_judged_only_at_a_measured_function() {
    let target = "uncovered";
    let judged = |file: &'static str, line: usize| {
        orphans(Dimension::TestQuality, target, None, 5, move |a| {
            let measured = crate::domain::FunctionPlace::new(file, line, 0);
            a.summary.measured_functions.push(measured);
            let function = super::make_fa_with_complexity(file, line, Default::default());
            a.results.push(function);
        })
        .len()
    };
    assert_eq!(judged("src/x.rs", 5), 1, "{target}: measured, stale");
    assert_eq!(judged("src/x.rs", 40), 0, "{target}: another function");
    assert_eq!(judged("src/y.rs", 5), 0, "{target}: another file");
    // A measured test it reaches: nothing it could excuse is there, so it
    // is stale as before (#89 R13-04).
    let at_a_test = orphans(Dimension::TestQuality, target, None, 5, |a| {
        let measured = crate::domain::FunctionPlace::new("src/x.rs", 5, 0);
        a.summary.measured_functions.push(measured);
        let mut test = super::make_fa_with_complexity("src/x.rs", 5, Default::default());
        test.is_test = true;
        a.results.push(test);
    });
    assert_eq!(at_a_test.len(), 1, "{target}: a measured test");
    let unmeasured = orphans(Dimension::TestQuality, target, None, 5, |_| {});
    assert_eq!(unmeasured.len(), 0, "{target}: no report");
    let other = orphans(Dimension::TestQuality, "no_assertion", None, 5, |_| {});
    assert_eq!(
        other.len(),
        1,
        "a marker of another kind is judged as before"
    );
}

/// A marker above an `impl` reaches every method in it. It excuses a
/// finding only if every function it reaches that is no test got a run: a
/// method compiled out of the test build has none, and the finding the
/// marker is there for may be that method's (#89 R12-04).
#[test]
fn a_coverage_marker_is_judged_only_where_all_it_reaches_was_measured() {
    let method = |line: usize, is_test: bool| {
        let mut f = super::make_fa_with_complexity("src/x.rs", line, Default::default());
        f.is_test = is_test;
        f
    };
    let target = "uncovered";
    let judged = |unmeasured: Option<(usize, bool)>| {
        orphans(Dimension::TestQuality, target, None, 5, move |a| {
            a.results.push(method(7, false));
            a.results
                .extend(unmeasured.map(|(line, test)| method(line, test)));
            let live = crate::domain::FunctionPlace::new("src/x.rs", 7, 0);
            a.summary.measured_functions.push(live);
        })
        .len()
    };
    assert_eq!(judged(None), 1, "{target}: all measured, stale");
    assert_eq!(judged(Some((9, false))), 0, "{target}: one without a run");
    assert_eq!(judged(Some((9, true))), 1, "{target}: a test without one");
    assert_eq!(judged(Some((40, false))), 1, "{target}: one out of reach");
}

/// A marker for untested logic is never judged stale: that the logic ran
/// is more than a report of where code began can show (`a? + b?` began
/// both operands and never added), and a stale marker would be made of
/// that guess (#89 R13). A marker for an uncovered function still is: its
/// run is measured. Branch coverage (#97) may judge it again.
#[test]
fn an_untested_logic_marker_is_never_judged_stale() {
    let judged = |target: &str| {
        orphans(Dimension::TestQuality, target, None, 5, |a| {
            let live = crate::domain::FunctionPlace::new("src/x.rs", 7, 0);
            a.summary.measured_functions.push(live);
            let function = super::make_fa_with_complexity("src/x.rs", 7, Default::default());
            a.results.push(function);
        })
        .len()
    };
    assert_eq!(judged("untested_logic"), 0);
    assert_eq!(judged("uncovered"), 1);
}

/// A run of another function counts for none in reach, though it stands on
/// the same line and column in another file, or on the same line.
#[test]
fn a_run_of_another_function_at_the_same_line_or_column_does_not_count() {
    use crate::domain::FunctionPlace;
    let target = "uncovered";
    let judged = |other: FunctionPlace| {
        orphans(Dimension::TestQuality, target, None, 5, move |a| {
            let live = super::make_fa_with_complexity("src/x.rs", 7, Default::default());
            let mut out = super::make_fa_with_complexity("src/x.rs", 9, Default::default());
            out.column = 4;
            a.results.extend([live, out]);
            let mut measured = vec![FunctionPlace::new("src/x.rs", 7, 0), other.clone()];
            measured.sort();
            a.summary.measured_functions = measured;
        })
        .len()
    };
    let elsewhere = FunctionPlace::new("src/y.rs", 9, 4);
    assert_eq!(judged(elsewhere), 0, "{target}: another file");
    let beside = FunctionPlace::new("src/x.rs", 9, 0);
    assert_eq!(judged(beside), 0, "{target}: another column");
    let itself = FunctionPlace::new("src/x.rs", 9, 4);
    assert_eq!(judged(itself), 1, "{target}: its own run");
}

/// A marker reaches the functions up to its item's end, the last line
/// included: one without a run whose name stands there keeps the marker
/// from being judged; one behind the item's end on that line is another
/// item's (#89 R14-05, where only the lines in reach are looked at).
#[test]
fn a_coverage_marker_reaches_up_to_its_items_end() {
    use crate::domain::{FunctionPlace, MarkerSpot};
    let judged = |unmeasured_column: usize| {
        let spot = MarkerSpot {
            line: 5,
            annotation: 5,
            start: 6,
            header: 6,
            header_column: Some(4),
            last: 9,
            end_column: Some(20),
            inner_items: Vec::new(),
        };
        let sups = std::collections::HashMap::from([(
            "src/x.rs".to_string(),
            vec![crate::findings::Suppression {
                spot,
                dimensions: vec![Dimension::TestQuality],
                reason: Some("r".to_string()),
                target: Some(target_of("uncovered", None)),
            }],
        )]);
        let mut a = super::orphan_support::empty_analysis();
        let live = super::make_fa_with_complexity("src/x.rs", 6, Default::default());
        let mut last = super::make_fa_with_complexity("src/x.rs", 9, Default::default());
        last.column = unmeasured_column;
        a.results.extend([live, last]);
        a.summary.measured_functions = vec![FunctionPlace::new("src/x.rs", 6, 0)];
        let config = crate::config::Config::default();
        let empty = std::collections::HashMap::new();
        crate::app::orphan_suppressions::detect_orphan_suppressions(&sups, &empty, &a, &config)
            .len()
    };
    assert_eq!(judged(8), 0, "on the last line, inside the item");
    assert_eq!(judged(24), 1, "on the last line, behind the item");
}
