//! Completeness of the near-duplicate search: every pair at or above
//! `similarity_threshold` is found, whatever else is in the project.

use std::collections::{BTreeSet, HashMap};

use proptest::prelude::*;

use crate::adapters::analyzers::dry::functions::{
    detect_duplicates, DuplicateGroup, DuplicateKind,
};
use crate::adapters::analyzers::dry::token_threshold::TestCode;
use crate::adapters::analyzers::dry::{collect_function_hashes, FunctionHashEntry};
use crate::adapters::shared::normalize::NormalizedToken;
use crate::config::sections::DuplicatesConfig;

fn config() -> DuplicatesConfig {
    DuplicatesConfig {
        min_tokens: 1,
        min_lines: 1,
        ..DuplicatesConfig::default()
    }
}

fn duplicates(
    parsed: &[(String, String, syn::File)],
    config: &DuplicatesConfig,
) -> Vec<DuplicateGroup> {
    detect_duplicates(parsed, config, &TestCode::default())
}

fn hashes(
    parsed: &[(String, String, syn::File)],
    config: &DuplicatesConfig,
) -> Vec<FunctionHashEntry> {
    collect_function_hashes(parsed, config, &TestCode::default())
}

fn parse(code: &str) -> Vec<(String, String, syn::File)> {
    let syntax = syn::parse_file(code).expect("parse failed");
    vec![("lib.rs".to_string(), code.to_string(), syntax)]
}

/// A function calling `methods` on its parameter, one statement each.
fn function(name: &str, methods: &[String], tail: &str) -> String {
    let body: String = methods.iter().map(|m| format!("x.{m}(); ")).collect();
    format!("fn {name}(x: X) {{ {body}{tail} }}\n")
}

fn methods(prefix: &str, n: usize) -> Vec<String> {
    (0..n).map(|i| format!("{prefix}{i}")).collect()
}

fn near_groups(groups: &[DuplicateGroup]) -> Vec<BTreeSet<String>> {
    groups
        .iter()
        .filter(|g| matches!(g.kind, DuplicateKind::NearDuplicate { .. }))
        .map(|g| g.entries.iter().map(|e| e.name.clone()).collect())
        .collect()
}

fn names(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| n.to_string()).collect()
}

#[test]
fn a_similar_pair_is_found_among_more_than_50_functions_of_the_same_size() {
    let original = methods("shared", 20);
    let mut changed = original.clone();
    changed[19] = "other".into();
    let mut code = function("original", &original, "") + &function("changed", &changed, "");
    for k in 0..60 {
        code += &function(&format!("filler_{k}"), &methods(&format!("f{k}_"), 20), "");
    }
    let parsed = parse(&code);

    let entries = hashes(&parsed, &config());
    assert_eq!(entries.len(), 62);
    assert!(
        entries
            .iter()
            .all(|e| e.tokens.len() == entries[0].tokens.len()),
        "fixture: every function must have the same size"
    );
    let near = near_groups(&duplicates(&parsed, &config()));
    assert_eq!(near, vec![names(&["original", "changed"])]);
}

#[test]
fn a_similar_pair_with_59_and_60_tokens_is_found() {
    let shared = methods("m", 19);
    let code = function("shorter", &shared, "return;") + &function("longer", &shared, "return; x");
    let parsed = parse(&code);

    let counts: Vec<usize> = hashes(&parsed, &config())
        .iter()
        .map(|e| e.tokens.len())
        .collect();
    assert_eq!(counts, vec![59, 60], "fixture: must straddle 60");
    let near = near_groups(&duplicates(&parsed, &config()));
    assert_eq!(near, vec![names(&["shorter", "longer"])]);
}

#[test]
fn a_near_copy_of_an_exact_group_is_found_and_names_the_members() {
    let original = methods("shared", 20);
    let mut changed = original.clone();
    changed[19] = "other".into();
    let code = function("copy_a", &original, "")
        + &function("copy_b", &original, "")
        + &function("changed", &changed, "");
    let groups = duplicates(&parse(&code), &config());

    let exact: Vec<usize> = groups
        .iter()
        .filter(|g| matches!(g.kind, DuplicateKind::Exact))
        .map(|g| g.entries.len())
        .collect();
    assert_eq!(exact, vec![2], "the exact finding itself is unchanged");
    assert_eq!(
        near_groups(&groups),
        vec![names(&["copy_a", "copy_b", "changed"])]
    );
}

#[test]
fn two_exact_groups_that_resemble_each_other_give_one_finding() {
    // One comparison per pair of representatives, not one per pair of members.
    let original = methods("shared", 20);
    let mut changed = original.clone();
    changed[19] = "other".into();
    let code = function("a1", &original, "")
        + &function("b1", &changed, "")
        + &function("a2", &original, "")
        + &function("b2", &changed, "");
    let groups = duplicates(&parse(&code), &config());
    assert_eq!(near_groups(&groups), vec![names(&["a1", "a2", "b1", "b2"])]);
}

#[test]
fn first_side_separates_the_two_classes_whichever_is_larger() {
    // Suppression markers are judged per side, so the split has to be the real
    // one. Unequal sides in both source orders, so no length mix-up can pass.
    let original = methods("shared", 20);
    let mut changed = original.clone();
    changed[19] = "other".into();
    let twins = function("a1", &original, "") + &function("a2", &original, "");
    let single = function("b", &changed, "");
    let cases = [
        (twins.clone() + &single, vec!["a1", "a2"], vec!["b"]),
        (single + &twins, vec!["b"], vec!["a1", "a2"]),
    ];
    for (code, left, right) in cases {
        let groups = duplicates(&parse(&code), &config());
        let near = groups
            .iter()
            .find(|g| matches!(g.kind, DuplicateKind::NearDuplicate { .. }))
            .expect("a near finding");
        let DuplicateKind::NearDuplicate { first_side, .. } = near.kind else {
            unreachable!()
        };
        let found: Vec<&str> = near.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(found[..first_side], left[..]);
        assert_eq!(found[first_side..], right[..]);
    }
}

// ── Property: equal to a plain comparison of all pairs ──────────

/// Deliberately naive multiset Jaccard, independent of the implementation.
fn naive_similarity(a: &[NormalizedToken], b: &[NormalizedToken]) -> f64 {
    let mut counts: HashMap<&NormalizedToken, (usize, usize)> = HashMap::new();
    a.iter().for_each(|t| counts.entry(t).or_default().0 += 1);
    b.iter().for_each(|t| counts.entry(t).or_default().1 += 1);
    let intersection: usize = counts.values().map(|(x, y)| x.min(y)).sum();
    let union: usize = counts.values().map(|(x, y)| x.max(y)).sum();
    if union == 0 {
        1.0
    } else {
        intersection as f64 / union as f64
    }
}

type Pair = (String, String);

fn pair(a: &str, b: &str) -> Pair {
    (a.min(b).to_string(), a.max(b).to_string())
}

fn expected_pairs(entries: &[FunctionHashEntry], threshold: f64) -> BTreeSet<Pair> {
    let mut out = BTreeSet::new();
    for (i, a) in entries.iter().enumerate() {
        for b in &entries[i + 1..] {
            if a.hash != b.hash && naive_similarity(&a.tokens, &b.tokens) >= threshold {
                out.insert(pair(&a.name, &b.name));
            }
        }
    }
    out
}

/// The pairs a set of findings asserts: within a near finding, every two
/// members that are not exact copies of each other. A list, so that a pair
/// reported twice is visible.
fn reported_pairs(groups: &[DuplicateGroup], entries: &[FunctionHashEntry]) -> Vec<Pair> {
    let hash: HashMap<&str, u64> = entries.iter().map(|e| (e.name.as_str(), e.hash)).collect();
    let mut out = Vec::new();
    for group in groups {
        if !matches!(group.kind, DuplicateKind::NearDuplicate { .. }) {
            continue;
        }
        for (i, a) in group.entries.iter().enumerate() {
            for b in &group.entries[i + 1..] {
                if hash[a.name.as_str()] != hash[b.name.as_str()] {
                    out.push(pair(&a.name, &b.name));
                }
            }
        }
    }
    out.sort();
    out
}

/// Functions derived from a few base bodies by small edits, so the sample has
/// exact copies, near copies on both sides of any threshold, and strangers,
/// spread over a wide range of token counts.
fn project() -> impl Strategy<Value = String> {
    let base = prop::collection::vec(0..4usize, 3..45);
    let bases = prop::collection::vec(base, 1..4);
    let edits = prop::collection::vec((any::<prop::sample::Index>(), 0..3u8, 0..4usize), 0..6);
    let variants = prop::collection::vec((any::<prop::sample::Index>(), edits), 2..90);
    (bases, variants).prop_map(|(bases, variants)| {
        let mut code = String::new();
        for (n, (which, edits)) in variants.into_iter().enumerate() {
            let mut body = which.get(&bases).clone();
            for (at, op, value) in edits {
                let i = at.index(body.len());
                match op {
                    0 => body.insert(i, value),
                    1 if body.len() > 1 => drop(body.remove(i)),
                    _ => body[i] = value,
                }
            }
            let calls: Vec<String> = body.iter().map(|m| format!("m{m}")).collect();
            code += &function(&format!("f{n}"), &calls, "");
        }
        code
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn the_result_equals_a_plain_comparison_of_all_pairs(
        code in project(),
        threshold in prop::sample::select(vec![0.5, 0.7, 0.85, 0.9, 0.95, 1.0]),
    ) {
        let parsed = parse(&code);
        let config = DuplicatesConfig { similarity_threshold: threshold, ..config() };
        let entries = hashes(&parsed, &config);
        let reported = reported_pairs(&duplicates(&parsed, &config), &entries);
        let expected: Vec<Pair> = expected_pairs(&entries, threshold).into_iter().collect();
        prop_assert_eq!(reported, expected);
    }
}
