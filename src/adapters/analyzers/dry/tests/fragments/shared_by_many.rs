//! A fragment shared by many functions is one finding naming all of them,
//! however many there are.

use super::*;

const SHARED: &[&str] = &["alpha", "beta", "gamma"];

/// A function whose body calls `calls` on its argument, in order.
fn function(name: &str, calls: &[&str]) -> String {
    let body: String = calls.iter().map(|c| format!("    s.{c}();\n")).collect();
    format!("fn {name}(s: &mut S) {{\n{body}}}\n")
}

/// The fragment groups of `functions`, each as `(statements, function names)`.
fn groups_of(functions: &[(String, Vec<&str>)]) -> Vec<(usize, Vec<String>)> {
    let code: String = functions.iter().map(|(n, c)| function(n, c)).collect();
    let mut groups: Vec<(usize, Vec<String>)> =
        fragments_in(&[("lib.rs", code.as_str())], &low_threshold_config())
            .into_iter()
            .map(|g| {
                let names = g.entries.into_iter().map(|e| e.qualified_name).collect();
                (g.statement_count, names)
            })
            .collect();
    groups.sort();
    groups
}

fn named(entries: &[(&str, &[&'static str])]) -> Vec<(String, Vec<&'static str>)> {
    entries
        .iter()
        .map(|(n, c)| (n.to_string(), c.to_vec()))
        .collect()
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|n| n.to_string()).collect()
}

#[test]
fn a_fragment_is_one_group_on_both_sides_of_the_old_cap() {
    for count in [2, 3, 49, 50, 51, 120] {
        let functions: Vec<(String, Vec<&str>)> = (0..count)
            .map(|i| (format!("f{i}"), SHARED.to_vec()))
            .collect();
        let groups = groups_of(&functions);
        assert_eq!(groups.len(), 1, "{count} functions");
        assert_eq!(groups[0].0, 3, "{count} functions");
        assert_eq!(groups[0].1.len(), count, "{count} functions");
    }
}

#[test]
fn further_copies_do_not_hide_an_existing_pair() {
    let mut functions = named(&[("first", SHARED), ("second", SHARED)]);
    functions.extend((0..49).map(|i| (format!("t{i}"), SHARED.to_vec())));
    let groups = groups_of(&functions);
    let all: Vec<&String> = groups.iter().flat_map(|g| &g.1).collect();
    assert!(all.iter().any(|n| *n == "first") && all.iter().any(|n| *n == "second"));
}

/// `a` and `b` share all of `long`; `c` shares only `alpha beta gamma` with them.
#[track_caller]
fn assert_three_share_three_and_two_share_five(long: &[&'static str], c: &[&'static str]) {
    let groups = groups_of(&named(&[("a", long), ("b", long), ("c", c)]));
    let expected = vec![(3, names(&["a", "b", "c"])), (5, names(&["a", "b"]))];
    assert_eq!(groups, expected);
}

#[test]
fn two_functions_sharing_more_get_their_own_longer_group() {
    assert_three_share_three_and_two_share_five(
        &["alpha", "beta", "gamma", "delta", "epsilon"],
        &["alpha", "beta", "gamma", "other"],
    );
}

#[test]
fn a_shorter_tail_of_a_longer_match_is_not_reported_again() {
    assert_three_share_three_and_two_share_five(
        &["lead", "alpha", "beta", "gamma", "delta"],
        SHARED,
    );
}

#[test]
fn a_repetition_inside_one_function_alone_is_no_fragment() {
    let twice = &[
        "alpha", "beta", "gamma", "between", "alpha", "beta", "gamma",
    ];
    assert!(groups_of(&named(&[("a", twice)])).is_empty());
}

#[test]
fn a_run_of_alike_statements_is_one_fragment() {
    for length in [6, 12, 40] {
        let run = vec!["alpha"; length];
        let groups = groups_of(&named(&[("a", &run), ("b", &run)]));
        assert_eq!(groups, vec![(length, names(&["a", "b"]))], "{length}");
    }
}

#[test]
fn runs_of_different_length_leave_one_group_that_covers_the_shorter() {
    for (long, short) in [(12, 6), (40, 20), (13, 6)] {
        let (a, b) = (vec!["alpha"; long], vec!["alpha"; short]);
        let groups = groups_of(&named(&[("a", &a), ("b", &b)]));
        assert_eq!(groups.len(), 1, "{long}/{short}: {groups:?}");
        assert_eq!(groups[0].0, short, "{long}/{short}");
    }
}
