//! `// qual:recursive`: the calls of a recursion are no own calls. A marked
//! function's calls to itself are, and the calls around a ring of functions
//! that are each marked (`file` → `items` → `module` → `file`). A call is
//! resolved as leaf reclassification resolves it: by where it stands if it
//! sees a function declared in a body, by `call_resolution` otherwise.

use std::collections::{HashMap, HashSet};

use crate::adapters::analyzers::iosp::FunctionAnalysis;
use crate::adapters::shared::marked_declaration::{marker_of, MarkerLines};
use crate::app::call_resolution::Resolver;
use crate::app::call_targets::CallTargets;
use crate::app::call_targets::Target;
use crate::domain::analysis_data::LocalCall;

/// Remove the calls of a recursion from the functions marked with
/// `// qual:recursive`: a call that reaches the function itself, and a call
/// that reaches marked functions alone, which lead back to the caller
/// through marked functions alone. A call that may reach a function of the
/// ring is taken for the recursion, also where it may reach others: which
/// one a method call, a `cfg` twin's name or `G::<u8>::b` beside `impl
/// G<u16>`'s `b` means is the compiler's choice. That only takes a call
/// out, never adds a finding.
/// Integration: the marked, the rings among them, then the calls left.
pub(crate) fn apply_recursive_annotations(
    results: &mut [FunctionAnalysis],
    recursive_lines: &MarkerLines,
    targets: &mut CallTargets<'_>,
) {
    let marked = |fa: &FunctionAnalysis| {
        marker_of(recursive_lines, &fa.file, (fa.line, Some(fa.column))).is_some()
    };
    let marked: Vec<bool> = results.iter().map(marked).collect();
    let calls = Calls { targets };
    let placed = Placed(&targets.resolver);
    let rings = Rings::of(results, &marked, &calls, &placed);
    let left = rings.calls_left(results, &calls, &placed);
    apply(results, targets, left);
}

/// Put the calls left in place of the calls of each marked function, and
/// take the paths of a recursion out of the targets of the calls that keep
/// others.
/// Operation: assignments per marked function.
fn apply(results: &mut [FunctionAnalysis], targets: &mut CallTargets<'_>, left: Vec<Left>) {
    left.into_iter().for_each(|left| {
        let i = left.function;
        results[i].own_calls = left.own;
        results[i].local_calls = left.local;
        // `call_paths` stays: nothing reads it once every call is resolved.
        left.recursion
            .iter()
            .for_each(|(call, paths)| targets.drop_paths(i, call, paths));
    });
}

/// What a marked function keeps: its own calls and local calls left, and
/// for each own call kept, the paths it is written as that are a recursion,
/// by their place among its targets.
struct Left {
    function: usize,
    own: Vec<String>,
    local: Vec<LocalCall>,
    recursion: Vec<(String, Vec<usize>)>,
}

/// Which functions a call can reach.
struct Calls<'r> {
    /// What each call of each function reaches.
    targets: &'r CallTargets<'r>,
}

impl Calls<'_> {
    /// What the calls `call` of function `i` stands for may reach: every
    /// candidate.
    /// Operation: lookup.
    fn possible(&self, i: usize, call: &str) -> Vec<usize> {
        let targets = self.targets.targets(i, call).iter();
        targets.flat_map(candidates).copied().collect()
    }

    /// For each path the call `call` of function `i` is written as, whether
    /// it is a recursion through `ring` (`i` and the marked functions that
    /// lead back to it): one of the functions it may reach is in the ring.
    /// Operation: one decision per path.
    fn recursion(&self, i: usize, call: &str, ring: &HashSet<usize>) -> Vec<bool> {
        let in_ring = |target: &Target| candidates(target).iter().any(|j| ring.contains(j));
        self.targets.targets(i, call).iter().map(in_ring).collect()
    }
}

/// Every function `target` may reach.
/// Operation: match.
fn candidates(target: &Target) -> &[usize] {
    match target {
        Target::Exact(found) | Target::Imported(found) | Target::Guess(found) => found,
        // Its links are `FunctionAnalysis.trait_calls` (`Rings::of`).
        Target::Nothing | Target::Through => &[],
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
                let spelled = f.own_calls.iter().flat_map(|c| calls.possible(i, c));
                let local = f.local_calls.iter().flat_map(|l| placed.of(f, &l.places));
                // A call through a trait is no own call, but a link to any
                // function of its name.
                let traits = f.trait_calls.iter().flat_map(|n| placed.0.named(n));
                let links = spelled.chain(local).chain(traits.copied());
                (i, links.filter(is_marked).collect())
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
    ) -> Vec<Left> {
        self.of
            .iter()
            .map(|(&i, ring)| {
                let f = &results[i];
                let in_ring = |j: &usize| ring.contains(j);
                // Each path a name is written as is a call of its own: the
                // name goes where all of them are a recursion, the paths that
                // are go where only some are.
                let paths = |call: &String| (call.clone(), calls.recursion(i, call, ring));
                let by_call: Vec<(String, Vec<bool>)> = f.own_calls.iter().map(paths).collect();
                let all = |r: &[bool]| !r.is_empty() && r.iter().all(|&b| b);
                let itself = |call: &str| by_call.iter().any(|(c, r)| c == call && all(r));
                // A local call is a recursion where one of the functions it
                // may reach is in the ring, as a path is (`Calls::recursion`),
                // once each of its places is known.
                let recursion = |l: &LocalCall| {
                    let placed = placed.of(f, &l.places);
                    placed.len() == l.places.len() && placed.iter().any(in_ring)
                };
                let kept = f.own_calls.iter().filter(|c| !itself(c)).cloned().collect();
                let local = f.local_calls.iter();
                let local = local.filter(|l| !recursion(l) && (l.only || !itself(&l.name)));
                let some = |(call, r): &(String, Vec<bool>)| {
                    let at: Vec<usize> = r
                        .iter()
                        .enumerate()
                        .filter(|(_, b)| **b)
                        .map(|(k, _)| k)
                        .collect();
                    (!at.is_empty() && !all(r)).then(|| (call.clone(), at))
                };
                Left {
                    function: i,
                    own: kept,
                    local: local.cloned().collect(),
                    recursion: by_call.iter().filter_map(some).collect(),
                }
            })
            .collect()
    }
}
