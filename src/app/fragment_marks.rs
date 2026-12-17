//! Which places of a shared fragment a `qual:allow(dry, fragment)` marker
//! excuses.
//!
//! The unit is a *pair* of places in different functions: it is excused when
//! a marker reaches either end, or any statement of the run of matching
//! windows behind both (so a shorter fragment inside a longer marked one is
//! covered for the pairs the longer one reports). A pair that lies inside one
//! longer fragment is that fragment's pair and is left to it. A place counts
//! with every start folded into it by overlap.

use std::collections::HashMap;

use crate::adapters::analyzers::dry::fragments::{FragmentContext, FragmentGroup};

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

/// A group with its markers, and for every function of the group the nearest
/// marked statement at or before each statement.
struct Judge<'a> {
    group: &'a FragmentGroup,
    marks: &'a Marks<'a>,
    context: Option<&'a FragmentContext>,
    nearest: HashMap<usize, Vec<Option<usize>>>,
}

impl<'a> Judge<'a> {
    /// Operation: one pass per function over its statements.
    fn new(group: &'a FragmentGroup, marks: &'a Marks<'a>) -> Self {
        let context = group.context.as_deref();
        let mut nearest = HashMap::new();
        for entry in &group.entries {
            let Some(c) = context else { continue };
            nearest.entry(entry.function).or_insert_with(|| {
                let mut last = None;
                (0..c.lines.statements(entry.function))
                    .map(|stmt| {
                        let reached = c
                            .lines
                            .line(entry.function, stmt)
                            .is_some_and(|line| (marks.at)(&entry.file, line));
                        last = if reached { Some(stmt) } else { last };
                        last
                    })
                    .collect()
            });
        }
        Judge {
            group,
            marks,
            context,
            nearest,
        }
    }

    /// Every start the entries stand for: the first, and each later one
    /// folded into it that begins the same run of windows.
    /// Operation: range filter over the window hashes.
    fn places(&self) -> Vec<Place> {
        let windows = self
            .context
            .map_or(0, |c| c.windows.windows_in(self.group.statement_count));
        let folded = |function: usize, from: usize, last: Option<usize>| -> Vec<usize> {
            let same = |s: &usize| {
                self.context
                    .is_some_and(|c| c.windows.same_run(function, *s, from, windows))
            };
            last.map_or_else(Vec::new, |to| (from + 1..=to).filter(same).collect())
        };
        self.group
            .entries
            .iter()
            .enumerate()
            .flat_map(|(entry, e)| {
                let first = e.reach.first_stmt;
                std::iter::once(first)
                    .chain(folded(e.function, first, e.reach.overlap_stmt))
                    .map(move |stmt| Place {
                        entry,
                        function: e.function,
                        stmt,
                    })
            })
            .collect()
    }

    /// How far back from the place a marker is, if one reaches it or a
    /// statement above it.
    /// Operation: table lookup with a fallback for a group without context.
    fn distance(&self, p: Place) -> Option<usize> {
        match self.nearest.get(&p.function) {
            Some(table) => table.get(p.stmt).copied().flatten().map(|m| p.stmt - m),
            None => {
                let e = &self.group.entries[p.entry];
                (self.marks.at)(&e.file, e.start_line).then_some(0)
            }
        }
    }

    /// Whether the windows behind both places agree for `steps` statements.
    /// Operation: walk back along the diagonal.
    fn agree_back(&self, x: Place, y: Place, steps: usize) -> bool {
        self.context.is_some_and(|c| {
            steps <= x.stmt.min(y.stmt)
                && (1..=steps).all(|i| {
                    let hash = c.windows.hash(x.function, x.stmt - i);
                    hash.is_some() && hash == c.windows.hash(y.function, y.stmt - i)
                })
        })
    }

    /// Whether a marker excuses the pair, or a longer fragment owns it.
    /// Operation: cheap marker test first, then ownership, then the walk.
    fn excuses(&self, x: Place, y: Place) -> bool {
        let reach = |p: Place| self.distance(p).filter(|d| *d <= p.stmt);
        let near = match (reach(x), reach(y)) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        if near == Some(0) {
            return true;
        }
        let owned = self.context.is_some_and(|c| {
            c.regions.shared(
                (x.function, x.stmt),
                (y.function, y.stmt),
                self.group.statement_count,
            )
        });
        owned || near.is_some_and(|steps| self.agree_back(x, y, steps))
    }

    /// The first pair in different functions nothing excuses.
    /// Operation: pair search with early exit.
    fn first_open(&self, places: &[Place]) -> Option<(Place, Place)> {
        places.iter().enumerate().find_map(|(i, x)| {
            places[i + 1..]
                .iter()
                .find(|y| x.function != y.function && !self.excuses(*x, **y))
                .map(|y| (*x, *y))
        })
    }
}

/// Whether any file of the group holds a fragment marker at all.
/// Operation: lookup per entry.
fn mentions_marker(group: &FragmentGroup, marks: &Marks) -> bool {
    group.entries.iter().any(|e| (marks.anywhere)(&e.file))
}

/// Whether the markers excuse every pair of the group.
/// Operation: guard, then the absence of an open pair; calls in closures.
pub(crate) fn excused(group: &FragmentGroup, marks: &Marks) -> bool {
    let relevant = || mentions_marker(group, marks);
    let judged = || Judge::new(group, marks).all_excused();
    relevant() && judged()
}

impl Judge<'_> {
    /// Operation: marker and pair tests over the places.
    fn all_excused(&self) -> bool {
        let places = self.places();
        let any_marked = places.iter().any(|p| self.distance(*p) == Some(0));
        let spans_functions = places.iter().any(|p| p.function != places[0].function);
        (any_marked || spans_functions) && self.first_open(&places).is_none()
    }

    /// The lines to show for each entry: an open pair's two places, and for
    /// every other entry its first place open against one of them.
    /// Operation: pair search, then a lookup per entry.
    fn open_stmts(&self) -> Option<Vec<Option<usize>>> {
        let places = self.places();
        let (x, y) = self.first_open(&places)?;
        let mut chosen: Vec<Option<usize>> = vec![None; self.group.entries.len()];
        chosen[x.entry] = Some(x.stmt);
        chosen[y.entry] = Some(y.stmt);
        for p in &places {
            let open_against = |q: Place| p.function != q.function && !self.excuses(*p, q);
            if chosen[p.entry].is_none() && (open_against(x) || open_against(y)) {
                chosen[p.entry] = Some(p.stmt);
            }
        }
        Some(chosen)
    }
}

/// Show an open pair, so the lines of a finding that stays reported belong
/// together.
/// Integration: guard, choice, then the move of each entry.
pub(crate) fn show_open(group: &mut FragmentGroup, marks: &Marks) {
    let chosen = mentions_marker(group, marks)
        .then(|| Judge::new(group, marks).open_stmts())
        .flatten();
    if let (Some(chosen), Some(context)) = (chosen, group.context.clone()) {
        let count = group.statement_count;
        for (entry, stmt) in group.entries.iter_mut().zip(chosen) {
            relocate(entry, stmt, count, &context);
        }
    }
}

/// Point `entry` at statement `stmt`, if one was chosen.
/// Operation: line lookup and field updates.
fn relocate(
    entry: &mut crate::adapters::analyzers::dry::fragments::FragmentEntry,
    stmt: Option<usize>,
    count: usize,
    context: &FragmentContext,
) {
    let Some(stmt) = stmt else { return };
    if let Some((start, end)) = context.lines.span(entry.function, stmt, stmt + count - 1) {
        entry.start_line = start;
        entry.end_line = end;
        entry.reach.stmt_start = stmt;
    }
}
