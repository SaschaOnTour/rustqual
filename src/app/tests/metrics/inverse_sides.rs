//! `qual:inverse` and `qual:allow` on near-duplicate findings whose sides hold
//! exact copies. A marker may silence such a finding only if it excuses every
//! pair across the two sides.

use super::*;

/// The classes {encode, encode_copy} and {decode}, or {encode} and
/// {decode, decode_copy}, as one near-duplicate finding.
const TWO_ENCODERS: (&[&str], usize) = (&["encode", "encode_copy", "decode"], 2);
const TWO_DECODERS: (&[&str], usize) = (&["encode", "decode", "decode_copy"], 1);

fn line_of(i: usize) -> usize {
    10 + 20 * i
}

fn finding((names, first_side): (&[&str], usize)) -> Vec<DuplicateGroup> {
    vec![DuplicateGroup {
        entries: names
            .iter()
            .enumerate()
            .map(|(i, name)| DuplicateEntry {
                column: 0,
                name: name.to_string(),
                qualified_name: name.to_string(),
                file: "codec.rs".to_string(),
                line: line_of(i),
            })
            .collect(),
        kind: DuplicateKind::NearDuplicate {
            similarity: 0.91,
            first_side,
        },
        suppressed: false,
    }]
}

fn line_above(shape: (&[&str], usize), name: &str) -> usize {
    line_of(shape.0.iter().position(|n| *n == name).unwrap()) - 1
}

/// Whether the finding is suppressed by `qual:inverse(target)` markers, given
/// as (annotated function, target).
fn inverse(shape: (&[&str], usize), markers: &[(&str, &str)]) -> bool {
    let mut groups = finding(shape);
    let lines = markers
        .iter()
        .map(|(at, target)| {
            (
                crate::report::test_support::marker_above(line_above(shape, at)),
                target.to_string(),
            )
        })
        .collect();
    mark_inverse_suppressions(
        &mut groups,
        &[("codec.rs".to_string(), lines)].into(),
        &Default::default(),
    );
    groups[0].suppressed
}

/// Whether the finding is suppressed by `qual:allow(dry, duplicate)` markers on `marked`.
fn allow(shape: (&[&str], usize), marked: &[&str]) -> bool {
    let mut groups = finding(shape);
    let sups = marked
        .iter()
        .map(|name| Suppression {
            spot: crate::domain::MarkerSpot::at(line_above(shape, name)),
            dimensions: vec![crate::findings::Dimension::Dry],
            reason: None,
            target: Some(crate::domain::SuppressionTarget::Boolean {
                name: "duplicate".into(),
            }),
        })
        .collect();
    mark_dry_suppressions(&mut groups, &[("codec.rs".to_string(), sups)].into());
    groups[0].suppressed
}

#[test]
fn inverse_markers_linking_every_cross_pair_suppress() {
    assert!(inverse(
        TWO_ENCODERS,
        &[("encode", "decode"), ("encode_copy", "decode")]
    ));
    assert!(inverse(
        TWO_DECODERS,
        &[("encode", "decode"), ("decode_copy", "encode")]
    ));
}

#[test]
fn an_inverse_link_to_one_member_does_not_cover_its_exact_copies() {
    assert!(!inverse(TWO_DECODERS, &[("encode", "decode")]));
    assert!(!inverse(TWO_ENCODERS, &[("encode", "decode")]));
}

#[test]
fn an_inverse_marker_within_one_side_does_not_hide_the_other_side() {
    assert!(!inverse(TWO_ENCODERS, &[("encode", "encode_copy")]));
    assert!(!inverse(TWO_ENCODERS, &[("encode_copy", "encode")]));
}

#[test]
fn an_allow_on_one_exact_copy_does_not_hide_the_third_function() {
    assert!(!allow(TWO_ENCODERS, &["encode"]));
    assert!(!allow(TWO_ENCODERS, &["encode_copy"]));
}

#[test]
fn an_allow_on_a_whole_side_suppresses() {
    assert!(allow(TWO_ENCODERS, &["encode", "encode_copy"]));
    assert!(allow(TWO_ENCODERS, &["decode"]));
    assert!(allow(TWO_DECODERS, &["encode"]));
}

/// Whether a finding over `shape` is suppressed by the given markers, addressed
/// by entry index so that several entries may share a name.
fn marked(mut groups: Vec<DuplicateGroup>, allowed: &[usize], inverses: &[(usize, &str)]) -> bool {
    let at = |i: usize| line_of(i) - 1;
    let sups = allowed
        .iter()
        .map(|&i| Suppression {
            spot: crate::domain::MarkerSpot::at(at(i)),
            dimensions: vec![crate::findings::Dimension::Dry],
            reason: None,
            target: Some(crate::domain::SuppressionTarget::Boolean {
                name: "duplicate".into(),
            }),
        })
        .collect();
    let lines = inverses
        .iter()
        .map(|(i, target)| {
            (
                crate::report::test_support::marker_above(at(*i)),
                target.to_string(),
            )
        })
        .collect();
    let sups = [("codec.rs".to_string(), sups)].into();
    mark_dry_suppressions(&mut groups, &sups);
    mark_inverse_suppressions(
        &mut groups,
        &[("codec.rs".to_string(), lines)].into(),
        &sups,
    );
    groups[0].suppressed
}

fn exact(names: &[&str]) -> Vec<DuplicateGroup> {
    let mut groups = finding((names, 0));
    groups[0].kind = DuplicateKind::Exact;
    groups
}

#[test]
fn an_allow_and_an_inverse_marker_can_cover_one_finding_together() {
    let group = || finding((&["a", "b", "c"], 2));
    assert!(marked(group(), &[0], &[(1, "c")]));
    assert!(marked(group(), &[1], &[(2, "a")]));
    assert!(!marked(group(), &[0], &[]));
    assert!(!marked(group(), &[], &[(1, "c")]));
}

#[test]
fn an_inverse_marker_naming_its_own_function_links_nothing() {
    assert!(!marked(
        exact(&["encode", "unrelated"]),
        &[],
        &[(0, "encode")]
    ));
    assert!(marked(exact(&["encode", "decode"]), &[], &[(0, "decode")]));
}

#[test]
fn an_inverse_target_matching_several_functions_links_none_of_them() {
    let near = || finding((&["encode", "decode", "decode"], 1));
    assert!(!marked(near(), &[], &[(0, "decode")]));
    assert!(marked(near(), &[], &[(1, "encode"), (2, "encode")]));
    assert!(!marked(
        exact(&["encode", "decode", "decode"]),
        &[],
        &[(0, "decode")]
    ));
}

#[test]
fn a_namesake_on_the_markers_own_side_does_not_make_the_target_ambiguous() {
    let near = finding((&["encode", "decode", "decode"], 2));
    assert!(marked(near, &[], &[(0, "decode"), (1, "decode")]));
}

/// Whether a fragment shared by `count` functions is suppressed when the first
/// `marked` of them carry `qual:allow(dry)`.
fn fragment_allowed(count: usize, marked: usize) -> bool {
    let names: Vec<String> = (0..count).map(|i| format!("f{i}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    fragment_in(&names, &(0..marked).collect::<Vec<_>>())
}

#[test]
fn an_allow_hides_a_shared_fragment_only_if_it_excuses_every_pair() {
    assert!(!fragment_allowed(2, 0));
    assert!(fragment_allowed(2, 1));
    assert!(!fragment_allowed(3, 1));
    assert!(fragment_allowed(3, 2));
    assert!(!fragment_allowed(5, 3));
    assert!(fragment_allowed(5, 4));
}

/// Whether a fragment found once per entry of `functions` is suppressed when
/// the entries at `marked` carry `qual:allow(dry, fragment)`.
fn fragment_in(functions: &[&str], marked: &[usize]) -> bool {
    let mut groups = vec![FragmentGroup {
        entries: functions
            .iter()
            .enumerate()
            .map(|(i, name)| FragmentEntry {
                function_at: (0, 0),
                function: functions.iter().position(|f| f == name).unwrap(),
                qualified_name: name.to_string(),
                file: "codec.rs".to_string(),
                start_line: line_of(i),
                start_column: 0,
                end_line: line_of(i) + 3,
                first_stmt: 0,
                overlap_stmt: None,
            })
            .collect(),
        statement_count: 3,
        suppressed: false,
        context: None,
        used_markers: vec![],
    }];
    let sups = marked
        .iter()
        .map(|&i| Suppression {
            spot: crate::domain::MarkerSpot::at(line_of(i) - 1),
            dimensions: vec![crate::findings::Dimension::Dry],
            reason: None,
            target: Some(crate::domain::SuppressionTarget::Boolean {
                name: "fragment".into(),
            }),
        })
        .collect();
    mark_dry_suppressions(&mut groups, &[("codec.rs".to_string(), sups)].into());
    groups[0].suppressed
}

#[test]
fn two_places_in_one_function_are_not_a_pair_that_needs_excusing() {
    assert!(fragment_in(&["a", "a", "b"], &[2]));
    assert!(!fragment_in(&["a", "a", "b", "c"], &[2]));
    assert!(!fragment_in(&["a", "a", "b"], &[]));
}

#[test]
fn a_qualified_inverse_target_picks_one_of_several_namesakes() {
    let group = || {
        let mut groups = exact(&["encode", "decode", "decode"]);
        groups[0].entries[1].qualified_name = "A::decode".to_string();
        groups[0].entries[2].qualified_name = "B::decode".to_string();
        groups
    };
    assert!(marked(group(), &[], &[(0, "A::decode")]));
    assert!(!marked(group(), &[], &[(0, "decode")]));
}

#[test]
fn only_an_allow_for_duplicates_completes_an_inverse_link() {
    let with_allow_for = |target: &str| {
        let mut groups = finding((&["a", "b", "c"], 2));
        let parsed = crate::adapters::suppression::qual_allow::parse_suppression(
            line_of(0) - 1,
            &format!("// qual:allow(dry, {target}) reason: \"x\""),
        );
        let sups = [("codec.rs".to_string(), vec![parsed.unwrap()])].into();
        let lines = vec![(
            crate::report::test_support::marker_above(line_of(1) - 1),
            "c".to_string(),
        )];
        mark_inverse_suppressions(
            &mut groups,
            &[("codec.rs".to_string(), lines)].into(),
            &sups,
        );
        groups[0].suppressed
    };
    assert!(with_allow_for("duplicate"));
    assert!(!with_allow_for("fragment"));
}
