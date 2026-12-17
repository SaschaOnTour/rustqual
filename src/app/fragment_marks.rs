//! Which places of a shared fragment a `qual:allow(dry, fragment)` marker
//! excuses.
//!
//! The unit is a *pair* of places in different functions, as it was when
//! fragments were found pair by pair: a pair is excused when either end is
//! marked, or when the run of matching windows it belongs to begins at a
//! marked place. So a shorter fragment inside a longer marked one is covered
//! for the pairs the longer one reports, and only for those. A place counts
//! with every start folded into it by overlap, not just the first.

use crate::adapters::analyzers::dry::fragments::{FragmentContext, FragmentEntry, FragmentGroup};

/// Questions a marker lookup answers.
pub(crate) struct Marks<'a> {
    /// Whether a marker sits within the annotation window above `file:line`.
    pub(crate) at: &'a dyn Fn(&str, usize) -> bool,
    /// Whether `file` holds any fragment marker at all.
    pub(crate) anywhere: &'a dyn Fn(&str) -> bool,
}

/// One start of a fragment: an entry of the group and a statement in it.
#[derive(Clone, Copy)]
struct Place {
    entry: usize,
    function: usize,
    stmt: usize,
}

/// Every start the entries stand for: the first one, and each later start
/// folded into it that begins the same window.
/// Operation: range filter over the window hashes.
fn places(group: &FragmentGroup) -> Vec<Place> {
    let context = group.context.as_deref();
    let folded = |entry: &FragmentEntry| -> Vec<usize> {
        let (from, to) = (entry.reach.first_stmt, entry.reach.overlap_stmt);
        let same = |s: &usize| {
            context.is_some_and(|c| {
                c.hash(entry.function, *s).is_some()
                    && c.hash(entry.function, *s) == c.hash(entry.function, from)
            })
        };
        to.map_or_else(Vec::new, |last| (from + 1..=last).filter(same).collect())
    };
    group
        .entries
        .iter()
        .enumerate()
        .flat_map(|(entry, e)| {
            std::iter::once(e.reach.first_stmt)
                .chain(folded(e))
                .map(move |stmt| Place {
                    entry,
                    function: e.function,
                    stmt,
                })
        })
        .collect()
}

/// Where the run of matching windows through both places begins.
/// Operation: walk back along the diagonal while the windows agree.
fn run_start(context: Option<&FragmentContext>, x: Place, y: Place) -> (usize, usize) {
    let agree = |back: usize| {
        context.is_some_and(|c| {
            let (hx, hy) = (
                c.hash(x.function, x.stmt - back - 1),
                c.hash(y.function, y.stmt - back - 1),
            );
            hx.is_some() && hx == hy
        })
    };
    let mut back = 0;
    while back < x.stmt.min(y.stmt) && agree(back) {
        back += 1;
    }
    (x.stmt - back, y.stmt - back)
}

/// Whether the place's start line carries a marker.
/// Operation: line lookup, falling back to the entry's own line.
fn marked(group: &FragmentGroup, marks: &Marks, entry: usize, stmt: usize) -> bool {
    let e = &group.entries[entry];
    let line = group
        .context
        .as_deref()
        .and_then(|c| c.line(e.function, stmt))
        .unwrap_or(e.start_line);
    (marks.at)(&e.file, line)
}

/// Pairs of places in different functions that no marker excuses.
/// Operation: pair enumeration, lookups hidden in closures.
fn open_pairs<'a>(
    group: &'a FragmentGroup,
    marks: &'a Marks,
) -> impl Iterator<Item = (Place, Place)> + 'a {
    let all = places(group);
    let own = move |p: &Place| marked(group, marks, p.entry, p.stmt);
    let excused = move |x: &Place, y: &Place| {
        let (sx, sy) = run_start(group.context.as_deref(), *x, *y);
        own(x) || own(y) || marked(group, marks, x.entry, sx) || marked(group, marks, y.entry, sy)
    };
    let pairs: Vec<(Place, Place)> = all
        .iter()
        .enumerate()
        .flat_map(|(i, x)| all[i + 1..].iter().map(move |y| (*x, *y)))
        .filter(|(x, y)| x.function != y.function)
        .collect();
    pairs.into_iter().filter(move |(x, y)| !excused(x, y))
}

/// Whether the markers excuse every pair of the group.
/// Operation: guard, then emptiness of the open pairs.
pub(super) fn excused(group: &FragmentGroup, marks: &Marks) -> bool {
    if !group.entries.iter().any(|e| (marks.anywhere)(&e.file)) {
        return false;
    }
    let any_marked = places(group)
        .iter()
        .any(|p| marked(group, marks, p.entry, p.stmt));
    let spans_functions = group
        .entries
        .iter()
        .any(|e| e.function != group.entries[0].function);
    (any_marked || spans_functions) && open_pairs(group, marks).next().is_none()
}

/// Point each entry at its first start that still has an open pair, so a
/// finding kept alive by a later overlapping start shows that start.
/// Operation: minimum over the open pairs, line lookup in a closure.
pub(super) fn show_open(group: &mut FragmentGroup, marks: &Marks) {
    let Some(context) = group.context.clone() else {
        return;
    };
    let mut first: Vec<Option<usize>> = vec![None; group.entries.len()];
    for (x, y) in open_pairs(group, marks) {
        for p in [x, y] {
            first[p.entry] = Some(first[p.entry].map_or(p.stmt, |s| s.min(p.stmt)));
        }
    }
    let count = group.statement_count;
    for (entry, open) in group.entries.iter_mut().zip(first) {
        let Some(stmt) = open else { continue };
        if let Some((start, end)) = context.span(entry.function, stmt, stmt + count - 1) {
            entry.start_line = start;
            entry.end_line = end;
            entry.reach.stmt_start = stmt;
        }
    }
}
