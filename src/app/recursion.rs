//! `// qual:recursive`: the calls of a recursion are no own calls. A marked
//! function's calls to itself are, and the calls around a ring of functions
//! that are each marked (`file` → `items` → `module` → `file`). A call is
//! resolved as leaf reclassification resolves it: by where it stands if it
//! sees a function declared in a body, by `call_resolution` otherwise.

use std::collections::{HashMap, HashSet};

use crate::adapters::analyzers::iosp::FunctionAnalysis;
use crate::adapters::shared::marked_declaration::{marker_of, MarkerLines};
use crate::app::call_resolution::Resolver;
use crate::app::call_spellings::item_spellings;
use crate::app::call_targets::CallTargets;
use crate::app::call_targets::Target;
use crate::domain::analysis_data::LocalCall;

/// Remove the calls of a recursion from the functions marked with
/// `// qual:recursive`: a call that reaches the function itself, and a call
/// that reaches marked functions alone, which lead back to the caller
/// through marked functions alone. A call reaches what the resolver
/// resolves it to with certainty (`Target::certain`); a method call or a
/// `Self::` call that may reach the caller among others is taken as the
/// caller's own.
/// Integration: the marked, the rings among them, then the calls left.
pub(crate) fn apply_recursive_annotations(
    results: &mut [FunctionAnalysis],
    recursive_lines: &MarkerLines,
    targets: &CallTargets<'_>,
) {
    let marked = |fa: &FunctionAnalysis| {
        marker_of(recursive_lines, &fa.file, (fa.line, Some(fa.column))).is_some()
    };
    let marked: Vec<bool> = results.iter().map(marked).collect();
    let calls = Calls { targets };
    let placed = Placed(&targets.resolver);
    let rings = Rings::of(results, &marked, &calls, &placed);
    let left = rings.calls_left(results, &calls, &placed);
    apply(results, left);
}

/// Put the calls left in place of the calls of each marked function.
/// Operation: one assignment per marked function.
fn apply(results: &mut [FunctionAnalysis], left: Vec<(usize, Vec<String>, Vec<LocalCall>)>) {
    left.into_iter().for_each(|(i, own, local)| {
        results[i].own_calls = own;
        results[i].local_calls = local;
    });
}

/// Which functions a call can reach.
struct Calls<'r> {
    /// What each call of each function reaches.
    targets: &'r CallTargets<'r>,
}

impl Calls<'_> {
    /// What the calls `call` of function `i` stands for certainly reach.
    /// Operation: lookup.
    fn certain(&self, i: usize, call: &str) -> Vec<usize> {
        let targets = self.targets.targets(i, call).iter();
        targets.flat_map(|t| t.certain().to_vec()).collect()
    }

    /// Whether the call `call` of function `i` may reach `i` itself: it
    /// reaches `i` among others and is written as a method of its own
    /// (`.work()`, `Self::work`) or spells `i`'s own name (`walk` of a `cfg`
    /// twin, `G::<u8>::f`, `crate::S::f` through a re-export). Which one it
    /// means in a build is not known; taking it for the caller only leaves
    /// a call out.
    /// Operation: lookup + comparisons.
    fn may_be_itself(&self, i: usize, f: &FunctionAnalysis, call: &str) -> bool {
        let own_kind = call.starts_with('.') || call.starts_with("Self::");
        let targets = self.targets.targets(i, call);
        let items = self.targets.resolver.item_of(f, call);
        let spellings = item_spellings(f);
        // Every path the name is written as must be a self-call: one that
        // reaches another function keeps the call.
        let itself = |(target, item): (&Target, &String)| {
            let found = match target {
                Target::Exact(found) | Target::Imported(found) | Target::Guess(found) => found,
                Target::Nothing => return false,
            };
            found.contains(&i)
                && ((own_kind && f.parent_type.is_some()) || spellings.contains(item))
        };
        !targets.is_empty() && targets.iter().zip(&items).all(itself)
    }
}

/// The functions by where their names stand.
struct Placed<'r>(&'r Resolver<'r>);

impl Placed<'_> {
    /// The functions at `places` in `caller`'s file.
    /// Operation: lookups.
    fn of(&self, caller: &FunctionAnalysis, places: &[(usize, usize)]) -> Vec<usize> {
        let at = |place: &(usize, usize)| self.0.placed(&caller.file, *place);
        places.iter().filter_map(at).collect()
    }
}

/// For each marked function, the marked functions that lead back to it
/// through marked functions alone, itself among them.
struct Rings {
    of: HashMap<usize, HashSet<usize>>,
}

impl Rings {
    /// Operation: edges among the marked, then a walk from each.
    fn of(
        results: &[FunctionAnalysis],
        marked: &[bool],
        calls: &Calls<'_>,
        placed: &Placed<'_>,
    ) -> Self {
        let is_marked = |i: &usize| marked[*i];
        let edges: HashMap<usize, Vec<usize>> = (0..results.len())
            .filter(is_marked)
            .map(|i| {
                let f = &results[i];
                let spelled = f
                    .own_calls
                    .iter()
                    .flat_map(|c| calls.certain(i, c).to_vec());
                let local = f.local_calls.iter().flat_map(|l| placed.of(f, &l.places));
                (i, spelled.chain(local).filter(is_marked).collect())
            })
            .collect();
        let mut of: HashMap<usize, HashSet<usize>> = HashMap::new();
        edges.keys().for_each(|&start| {
            let mut seen = HashSet::new();
            let mut todo = vec![start];
            while let Some(i) = todo.pop() {
                let next = edges.get(&i).into_iter().flatten();
                todo.extend(next.filter(|&&j| seen.insert(j)));
            }
            // `start` reaches each of `seen`: so it leads back to them.
            seen.into_iter().for_each(|j| {
                of.entry(j).or_default().insert(start);
            });
            of.entry(start).or_default().insert(start);
        });
        Self { of }
    }

    /// The calls each marked function keeps: those that cannot be part of a
    /// recursion through it.
    /// Operation: filters per marked function.
    fn calls_left(
        &self,
        results: &[FunctionAnalysis],
        calls: &Calls<'_>,
        placed: &Placed<'_>,
    ) -> Vec<(usize, Vec<String>, Vec<LocalCall>)> {
        self.of
            .iter()
            .map(|(&i, ring)| {
                let f = &results[i];
                let in_ring = |j: &usize| ring.contains(j);
                let itself = |call: &str| {
                    let certain = calls.certain(i, call);
                    (!certain.is_empty() && certain.iter().all(in_ring))
                        || calls.may_be_itself(i, f, call)
                };
                let recursion = |l: &LocalCall| {
                    let placed = placed.of(f, &l.places);
                    !placed.is_empty()
                        && placed.len() == l.places.len()
                        && placed.iter().all(in_ring)
                };
                let kept = f.own_calls.iter().filter(|c| !itself(c)).cloned().collect();
                let local = f.local_calls.iter();
                let local = local.filter(|l| !recursion(l) && (l.only || !itself(&l.name)));
                (i, kept, local.cloned().collect())
            })
            .collect()
    }
}
