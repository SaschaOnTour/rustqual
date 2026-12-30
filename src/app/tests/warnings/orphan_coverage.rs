//! Markers for coverage findings and what the report measured.

use super::orphan_target_helpers::*;
use crate::findings::Dimension;

/// A marker for a coverage finding is judged only where it reaches a
/// function the report measured: elsewhere (another line, another file, no
/// report) nothing could have found the finding it excuses.
#[test]
fn a_coverage_marker_is_judged_only_at_a_measured_function() {
    for target in ["uncovered", "untested_logic"] {
        let judged = |file: &'static str, line: usize| {
            orphans(Dimension::TestQuality, target, None, 5, move |a| {
                let measured = crate::domain::FunctionPlace::new(file, line, 0);
                a.summary.measured_functions.push(measured);
            })
            .len()
        };
        assert_eq!(judged("src/x.rs", 5), 1, "{target}: measured, stale");
        assert_eq!(judged("src/x.rs", 40), 0, "{target}: another function");
        assert_eq!(judged("src/y.rs", 5), 0, "{target}: another file");
        let unmeasured = orphans(Dimension::TestQuality, target, None, 5, |_| {});
        assert_eq!(unmeasured.len(), 0, "{target}: no report");
    }
    let other = orphans(Dimension::TestQuality, "no_assertion", None, 5, |_| {});
    assert_eq!(
        other.len(),
        1,
        "a marker of another kind is judged as before"
    );
}
