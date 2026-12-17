//! Grouping statement windows into maximal shared fragments.
//!
//! Windows with the same hash start a candidate. It grows while all its
//! locations continue identically; where they diverge, the candidate is
//! reported at the length they all share and each subset that still agrees
//! grows on by itself. So a fragment shared by `n` functions is one finding
//! with `n` locations, instead of one per pair, and no group is too large to
//! report.

use std::collections::{BTreeMap, HashMap, HashSet};

/// A hashed window of consecutive statements within a function.
pub(crate) struct WindowEntry {
    pub(crate) fn_idx: usize,
    pub(crate) stmt_start: usize,
    pub(crate) hash: u64,
}

/// Where a fragment starts: `(function index, statement index)`.
type Location = (usize, usize);

/// A fragment and everywhere it occurs.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct SharedFragment {
    pub(crate) locations: Vec<Location>,
    pub(crate) statement_count: usize,
    /// Per location: the last start in the same function that overlaps it and
    /// was folded into it. A marker has to reach that start too.
    pub(crate) absorbed: Vec<Option<usize>>,
    /// Per location: every longer fragment that contains it, as
    /// `(index in the result, start statement of that place)`. A pair seen
    /// here is one the longer fragment already reports.
    pub(crate) containers: Vec<Vec<(usize, usize)>>,
}

/// Hash of the window starting at each location.
type Windows = HashMap<Location, u64>;

/// All maximal fragments shared by at least two functions.
/// Integration: index the windows, grow every root, tidy the result, note
/// what contains what.
pub(crate) fn shared_fragments(windows: &[WindowEntry], window_size: usize) -> Vec<SharedFragment> {
    let index = index_windows(windows);
    let grown: Vec<SharedFragment> = roots(&index)
        .into_iter()
        .flat_map(|root| grow(&index, root, window_size))
        .collect();
    let mut fragments = tidy(grown);
    attach_containers(&mut fragments);
    fragments
}

/// Operation: map construction.
fn index_windows(windows: &[WindowEntry]) -> Windows {
    windows
        .iter()
        .map(|w| ((w.fn_idx, w.stmt_start), w.hash))
        .collect()
}

/// Whether every location is preceded by the same window: the fragment then
/// starts further up, and is found from there.
/// Operation: lookups over the locations.
fn extends_left(index: &Windows, locations: &[Location]) -> bool {
    let before = |&(f, s): &Location| s.checked_sub(1).and_then(|p| index.get(&(f, p)));
    let first = locations.first().and_then(before);
    first.is_some() && locations.iter().all(|l| before(l) == first)
}

/// The classes of equal windows that are not the continuation of another one.
/// Operation: grouping by hash, predicate hidden in a closure.
fn roots(index: &Windows) -> Vec<Vec<Location>> {
    let continued = |locations: &[Location]| extends_left(index, locations);
    let mut classes: HashMap<u64, Vec<Location>> = HashMap::new();
    for (location, hash) in index {
        classes.entry(*hash).or_default().push(*location);
    }
    classes
        .into_values()
        .filter_map(|mut locations| {
            locations.sort_unstable();
            (locations.len() > 1 && !continued(&locations)).then_some(locations)
        })
        .collect()
}

/// Whether all locations lie in one function. Such a set is no fragment, and
/// neither is any subset of it.
/// Operation: comparison over the locations.
fn within_one_function(locations: &[Location]) -> bool {
    locations.iter().all(|l| l.0 == locations[0].0)
}

/// `locations` without those overlapping an earlier one in the same function.
/// Applied as each fragment is found: keeping the raw sets until the end costs
/// memory quadratic in the length of a run of alike statements. What is left
/// out is remembered as the last start folded into each kept place.
/// Operation: filtered copy, no own calls.
fn non_overlapping(locations: &[Location], statement_count: usize) -> SharedFragment {
    let mut kept: Vec<Location> = Vec::new();
    let mut absorbed: Vec<Option<usize>> = Vec::new();
    for &(f, s) in locations {
        let overlapped = kept
            .last()
            .is_some_and(|last| last.0 == f && s < last.1 + statement_count);
        match absorbed.last_mut() {
            Some(last) if overlapped => *last = Some(s),
            _ => {
                kept.push((f, s));
                absorbed.push(None);
            }
        }
    }
    SharedFragment {
        containers: vec![Vec::new(); kept.len()],
        locations: kept,
        statement_count,
        absorbed,
    }
}

/// Grow `root` to every maximal fragment it contains.
/// Operation: worklist over diverging subsets, own calls hidden in closures.
fn grow(index: &Windows, root: Vec<Location>, window_size: usize) -> Vec<SharedFragment> {
    let continued = |locations: &[Location]| extends_left(index, locations);
    let hopeless = |locations: &[Location]| within_one_function(locations);
    let report = |locations: &[Location], count: usize| non_overlapping(locations, count);
    let mut found = Vec::new();
    let mut pending = vec![(root, 1)];
    while let Some((locations, length)) = pending.pop() {
        if hopeless(&locations) {
            continue;
        }
        let mut next: BTreeMap<Option<u64>, Vec<Location>> = BTreeMap::new();
        for &(f, s) in &locations {
            let hash = index.get(&(f, s + length)).copied();
            next.entry(hash).or_default().push((f, s));
        }
        if next.len() == 1 && !next.contains_key(&None) {
            pending.push((locations, length + 1));
            continue;
        }
        let diverging = next
            .into_iter()
            .filter(|(hash, subset)| hash.is_some() && subset.len() > 1);
        pending.extend(diverging.map(|(_, subset)| (subset, length + 1)));
        if !continued(&locations) {
            found.push(report(&locations, length + window_size - 1));
        }
    }
    found
}

/// Whether every place of `inner` lies inside the places of `outer`, where
/// places that touch or overlap in one function count as one stretch: a
/// shorter fragment across the seam of two adjacent copies is still covered.
/// Operation: interval sweep, no own calls.
fn covers(outer: &SharedFragment, inner: &SharedFragment) -> bool {
    inner.locations.iter().all(|&(f, s)| {
        let end = s + inner.statement_count;
        let mut reach = s;
        for &(of, os) in &outer.locations {
            if (of, os) > (f, reach) {
                break;
            }
            if of == f {
                reach = reach.max(os + outer.statement_count);
            }
        }
        reach >= end
    })
}

/// Note, for every place of every fragment, the longer fragments around it.
/// Operation: per-function index and interval containment.
fn attach_containers(fragments: &mut [SharedFragment]) {
    let mut places: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    for (index, fragment) in fragments.iter().enumerate() {
        for &(f, s) in &fragment.locations {
            places.entry(f).or_default().push((index, s));
        }
    }
    let counts: Vec<usize> = fragments.iter().map(|f| f.statement_count).collect();
    for fragment in fragments.iter_mut() {
        let count = fragment.statement_count;
        fragment.containers = fragment
            .locations
            .iter()
            .map(|&(f, s)| {
                places[&f]
                    .iter()
                    .filter(|&&(h, os)| counts[h] > count && os <= s && s + count <= os + counts[h])
                    .copied()
                    .collect()
            })
            .collect();
    }
}

/// Drop fragments left in a single function and fragments that lie entirely
/// inside a longer one. Deterministic order.
/// Operation: longest-first filter, predicates hidden in closures.
fn tidy(mut grown: Vec<SharedFragment>) -> Vec<SharedFragment> {
    let hopeless = |locations: &[Location]| within_one_function(locations);
    let inside = |outer: &SharedFragment, inner: &SharedFragment| covers(outer, inner);
    grown.retain(|fragment| !hopeless(&fragment.locations));
    grown.sort_by(|a, b| (b.statement_count, &a.locations).cmp(&(a.statement_count, &b.locations)));
    let mut kept: Vec<SharedFragment> = Vec::new();
    // Only a fragment with a place in the same function can cover another.
    let mut by_function: HashMap<usize, Vec<usize>> = HashMap::new();
    for fragment in grown {
        let candidates = by_function.get(&fragment.locations[0].0);
        let covered =
            candidates.is_some_and(|known| known.iter().any(|&k| inside(&kept[k], &fragment)));
        if covered {
            continue;
        }
        let functions: HashSet<usize> = fragment.locations.iter().map(|l| l.0).collect();
        for function in functions {
            by_function.entry(function).or_default().push(kept.len());
        }
        kept.push(fragment);
    }
    kept.sort_by(|a, b| a.locations.cmp(&b.locations));
    kept
}
