//! `// qual:recursive`: the calls of a recursion are no own calls. A marked
//! function's calls to itself are, and the calls around a ring of functions
//! that are each marked (`file` → `items` → `module` → `file`). A call is
//! resolved as leaf reclassification resolves it: by where it stands if it
//! sees a function declared in a body, by its spelling otherwise.

use std::collections::{HashMap, HashSet};

use crate::adapters::analyzers::iosp::FunctionAnalysis;
use crate::adapters::shared::marked_declaration::{marker_of, MarkerLines};
use crate::app::leaf_reclassification::{as_spelled, call_spellings, known_spellings, resolved};
use crate::domain::analysis_data::LocalCall;

/// Remove the calls of a recursion from the functions marked with
/// `// qual:recursive`: a call that sees the function itself, one written
/// as the function's own kind is called (`b` for a free `b`, `.work()` or
/// `Self::work` for a method), and a call to a marked function that leads
/// back to the caller through marked functions alone. A free `b` calling
/// `S.b()` calls another function.
/// Integration: the marked, the rings among them, then the calls left.
pub(crate) fn apply_recursive_annotations(
    results: &mut [FunctionAnalysis],
    recursive_lines: &MarkerLines,
) {
    let marked = |fa: &FunctionAnalysis| {
        marker_of(recursive_lines, &fa.file, (fa.line, Some(fa.column))).is_some()
    };
    let marked: Vec<bool> = results.iter().map(marked).collect();
    let calls = Calls::of(results);
    let rings = Rings::of(results, &marked, &calls);
    let left = rings.calls_left(results, &calls);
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
struct Calls {
    known: HashSet<String>,
    /// Functions callable from anywhere, by each of their spellings.
    by_spelling: HashMap<String, Vec<usize>>,
    /// Every function by where its name stands.
    by_place: HashMap<(String, usize, usize), usize>,
}

impl Calls {
    /// Operation: two maps in one pass, own call in a closure.
    fn of(results: &[FunctionAnalysis]) -> Self {
        let spellings = |f: &FunctionAnalysis| call_spellings(f);
        let mut by_spelling: HashMap<String, Vec<usize>> = HashMap::new();
        let mut by_place = HashMap::new();
        results.iter().enumerate().for_each(|(i, f)| {
            by_place.insert((f.file.clone(), f.line, f.column), i);
            if f.enclosing.is_none() {
                spellings(f)
                    .into_iter()
                    .for_each(|s| by_spelling.entry(s).or_default().push(i));
            }
        });
        Self {
            known: known_spellings(results),
            by_spelling,
            by_place,
        }
    }

    /// What `call`, as `caller` writes it, can be.
    /// Operation: lookups.
    fn spelled(&self, caller: &FunctionAnalysis, call: &str) -> &[usize] {
        let spelled = as_spelled(call, caller);
        let end = resolved(&spelled, &self.known);
        let found = end.and_then(|end| self.by_spelling.get(end));
        found.map_or(&[], Vec::as_slice)
    }

    /// The functions at `places` in `caller`'s file.
    /// Operation: lookups.
    fn placed(&self, caller: &FunctionAnalysis, places: &[(usize, usize)]) -> Vec<usize> {
        let at = |&(line, column): &(usize, usize)| {
            let place = (caller.file.clone(), line, column);
            self.by_place.get(&place).copied()
        };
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
    fn of(results: &[FunctionAnalysis], marked: &[bool], calls: &Calls) -> Self {
        let is_marked = |i: &usize| marked[*i];
        let edges: HashMap<usize, Vec<usize>> = (0..results.len())
            .filter(is_marked)
            .map(|i| {
                let f = &results[i];
                let spelled = f
                    .own_calls
                    .iter()
                    .flat_map(|c| calls.spelled(f, c).to_vec());
                let local = f
                    .local_calls
                    .iter()
                    .flat_map(|l| calls.placed(f, &l.places));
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
        calls: &Calls,
    ) -> Vec<(usize, Vec<String>, Vec<LocalCall>)> {
        self.of
            .iter()
            .map(|(&i, ring)| {
                let f = &results[i];
                let own = call_spellings(f);
                let in_ring = |j: &usize| ring.contains(j);
                let itself = |call: &str| {
                    let spelled = as_spelled(call, f);
                    let end = resolved(&spelled, &calls.known);
                    end.is_some_and(|end| own.iter().any(|o| o == end))
                        || calls.spelled(f, call).iter().any(in_ring)
                };
                let recursion = |l: &LocalCall| {
                    let placed = calls.placed(f, &l.places);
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
