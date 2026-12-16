//! Near-duplicate search over whole functions.
//!
//! Functions with identical token streams form one class, and classes are
//! compared by a representative. The search is exhaustive: classes are sorted
//! by token count, and a class is compared with the larger ones until the size
//! ratio alone rules a match out. Jaccard similarity over multisets can never
//! exceed `smaller / larger`, and that ratio only falls further along the
//! sorted list, so stopping there loses no pair.

use super::functions::{members, DuplicateGroup, DuplicateKind};
use super::FunctionHashEntry;
use crate::adapters::shared::normalize::{token_multisets, TokenMultiset};

/// Two classes that resemble each other, by class index, `a < b`.
struct ClassMatch {
    a: usize,
    b: usize,
    similarity: f64,
}

/// One finding per pair of classes at or above `threshold`, naming the
/// members of both.
/// Integration: count tokens, match classes, build the findings.
pub(crate) fn find_near_duplicates(
    entries: &[FunctionHashEntry],
    classes: &[Vec<usize>],
    threshold: f64,
) -> Vec<DuplicateGroup> {
    let sets = token_multisets(classes.iter().map(|c| entries[c[0]].tokens.as_slice()));
    let matches = match_classes(&sets, threshold);
    build_groups(entries, classes, matches)
}

/// All pairs of multisets at or above `threshold`, in class order.
/// Operation: size-sorted sweep with a lossless cut-off.
fn match_classes(sets: &[TokenMultiset], threshold: f64) -> Vec<ClassMatch> {
    let mut by_size: Vec<usize> = (0..sets.len()).collect();
    by_size.sort_by_key(|&i| sets[i].token_count());
    let bound = |a: usize, b: usize| sets[a].similarity_bound(&sets[b]);
    let similarity = |a: usize, b: usize| sets[a].jaccard(&sets[b]);

    let mut matches = Vec::new();
    for (position, &smaller) in by_size.iter().enumerate() {
        for &larger in &by_size[position + 1..] {
            if bound(smaller, larger) < threshold {
                break;
            }
            let sim = similarity(smaller, larger);
            if sim >= threshold {
                matches.push(ClassMatch {
                    a: smaller.min(larger),
                    b: smaller.max(larger),
                    similarity: sim,
                });
            }
        }
    }
    matches.sort_unstable_by_key(|m| (m.a, m.b));
    matches
}

/// Turn class matches into findings.
/// Operation: entry construction.
fn build_groups(
    entries: &[FunctionHashEntry],
    classes: &[Vec<usize>],
    matches: Vec<ClassMatch>,
) -> Vec<DuplicateGroup> {
    let of = |indices| members(entries, indices);
    matches
        .into_iter()
        .map(|m| DuplicateGroup {
            entries: of(classes[m.a].iter().chain(&classes[m.b])),
            kind: DuplicateKind::NearDuplicate {
                similarity: m.similarity,
                first_side: classes[m.a].len(),
            },
            suppressed: false,
        })
        .collect()
}
