//! Which places of a shared fragment a `qual:allow(dry, fragment)` marker
//! excuses.
//!
//! The unit is a *pair* of places in different functions: it is excused when
//! a marker reaches either end, or any statement of the run of matching
//! windows behind both (so a shorter fragment inside a longer marked one is
//! covered for the pairs the longer one reports). A pair that lies inside one
//! longer fragment is that fragment's pair and is left to it. A place counts
//! with every start folded into it by overlap. The markers that excused a pair
//! are recorded, so the stale-marker check asks the same question.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::adapters::analyzers::dry::fragment_places::Place;
use crate::adapters::analyzers::dry::fragments::{FragmentContext, FragmentEntry, FragmentGroup};

/// For each statement of a function: the nearest marked statement at or
/// before it, with the line of the marker that reaches it.
type Nearest = Rc<Vec<Option<(usize, usize)>>>;

/// The line of the marker whose item reaches a place: file, (line, column).
type MarkerAt<'a> = &'a dyn Fn(&str, (usize, usize)) -> Option<usize>;

/// Questions a marker lookup answers, and what it remembers between groups.
pub(crate) struct Marks<'a> {
    at: MarkerAt<'a>,
    /// Whether `file` holds any fragment marker at all.
    anywhere: &'a dyn Fn(&str) -> bool,
    /// Per function, shared by every group of the run.
    nearest: RefCell<HashMap<usize, Nearest>>,
}

impl<'a> Marks<'a> {
    /// Operation: construction.
    pub(crate) fn new(at: MarkerAt<'a>, anywhere: &'a dyn Fn(&str) -> bool) -> Self {
        Marks {
            at,
            anywhere,
            nearest: RefCell::default(),
        }
    }

    /// The table of `function`, built once for the whole run.
    /// Operation: one pass over the function's statements.
    fn table(&self, function: usize, file: &str, context: &FragmentContext) -> Nearest {
        let build = || -> Nearest {
            let mut last = None;
            Rc::new(
                (0..context.lines.statements(function))
                    .map(|stmt| {
                        let marker = context
                            .lines
                            .start(function, stmt)
                            .and_then(|at| (self.at)(file, at));
                        last = marker.map(|m| (stmt, m)).or(last);
                        last
                    })
                    .collect(),
            )
        };
        self.nearest
            .borrow_mut()
            .entry(function)
            .or_insert_with(build)
            .clone()
    }
}

/// What the markers say about a group.
pub(crate) struct Verdict {
    /// Every pair of places is excused.
    pub(crate) excused: bool,
    /// The markers (`file`, line) that excused some pair.
    pub(crate) markers: Vec<(String, usize)>,
    /// For an open group, the statement to show for each entry.
    pub(crate) shown: Option<Vec<Option<usize>>>,
}

/// A group with its markers.
struct Judge<'a> {
    group: &'a FragmentGroup,
    marks: &'a Marks<'a>,
    tables: HashMap<usize, Nearest>,
}

impl<'a> Judge<'a> {
    /// Operation: one table per function of the group.
    fn new(group: &'a FragmentGroup, marks: &'a Marks<'a>) -> Self {
        let context = group.context.as_deref();
        let tables = context.map_or_else(HashMap::new, |c| {
            let table = |e: &FragmentEntry| (e.function, marks.table(e.function, &e.file, c));
            group.entries.iter().map(table).collect()
        });
        Judge {
            group,
            marks,
            tables,
        }
    }

    /// How far back from the place a marker is, and its line, if one reaches
    /// it or a statement above it.
    /// Operation: table lookup with a fallback for a group without context.
    fn reach(&self, p: Place) -> Option<(usize, usize)> {
        match self.tables.get(&p.function) {
            Some(table) => table
                .get(p.stmt)
                .copied()
                .flatten()
                .map(|(m, line)| (p.stmt - m, line)),
            None => {
                let e = &self.group.entries[p.entry];
                (self.marks.at)(&e.file, (e.start_line, e.start_column)).map(|line| (0, line))
            }
        }
    }

    /// The markers that excuse the pair, each with the entry whose file it is
    /// in: for each end, the nearest one if the run of windows reaches back
    /// to it.
    /// Operation: reach and walk per end.
    fn markers_for(&self, x: Place, y: Place) -> Vec<(usize, usize)> {
        [x, y]
            .into_iter()
            .filter_map(|p| self.reach(p).map(|r| (p.entry, r)))
            .filter(|(_, (steps, _))| *steps == 0 || self.group.run_agrees(x, y, *steps))
            .map(|(entry, (_, line))| (entry, line))
            .collect()
    }

    /// Whether a marker excuses the pair, or a longer fragment owns it.
    /// Operation: marker test first (it is cheap), then ownership.
    fn excuses(&self, x: Place, y: Place) -> bool {
        !self.markers_for(x, y).is_empty() || self.group.owns_pair(x, y)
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

    /// Operation: every pair with a marker behind one end, its markers.
    fn used_markers(&self, places: &[Place]) -> Vec<(String, usize)> {
        let marked: Vec<&Place> = places
            .iter()
            .filter(|p| self.reach(**p).is_some())
            .collect();
        let mut used: Vec<(String, usize)> = Vec::new();
        for x in marked {
            for y in places.iter().filter(|y| y.function != x.function) {
                for (entry, line) in self.markers_for(*x, *y) {
                    used.push((self.group.entries[entry].file.clone(), line));
                }
            }
        }
        used.sort();
        used.dedup();
        used
    }

    /// The statement to show for each entry: an open pair's two places, and
    /// for every other entry its first place open against one of them.
    /// Operation: a lookup per place.
    fn shown(&self, places: &[Place], (x, y): (Place, Place)) -> Vec<Option<usize>> {
        let mut chosen: Vec<Option<usize>> = vec![None; self.group.entries.len()];
        chosen[x.entry] = Some(x.stmt);
        chosen[y.entry] = Some(y.stmt);
        for p in places {
            let open_against = |q: Place| p.function != q.function && !self.excuses(*p, q);
            if chosen[p.entry].is_none() && (open_against(x) || open_against(y)) {
                chosen[p.entry] = Some(p.stmt);
            }
        }
        chosen
    }

    /// Operation: assembles the verdict from the helpers' answers.
    fn verdict(&self) -> Verdict {
        let places = self.group.places();
        let any_marked = places
            .iter()
            .any(|p| self.reach(*p).is_some_and(|r| r.0 == 0));
        let spans_functions = places.iter().any(|p| p.function != places[0].function);
        let open = self.first_open(&places);
        Verdict {
            excused: (any_marked || spans_functions) && open.is_none(),
            markers: self.used_markers(&places),
            shown: open.map(|pair| self.shown(&places, pair)),
        }
    }
}

/// What the markers say about `group`.
/// Operation: guard, then the judge's verdict; calls in closures.
pub(crate) fn judge(group: &FragmentGroup, marks: &Marks) -> Verdict {
    let relevant = || group.entries.iter().any(|e| (marks.anywhere)(&e.file));
    let judged = || Judge::new(group, marks).verdict();
    let unmarked = || Verdict {
        excused: false,
        markers: Vec::new(),
        shown: None,
    };
    // Without a marker in any of its files nothing excuses a group except
    // another fragment, and that is settled where fragments are found.
    if relevant() {
        judged()
    } else {
        unmarked()
    }
}

/// Apply a verdict: suppress, remember the markers, show an open pair.
/// Operation: field updates.
pub(crate) fn settle(group: &mut FragmentGroup, verdict: Verdict) {
    group.suppressed = verdict.excused;
    group.used_markers = verdict.markers;
    let context = group.context.clone();
    let count = group.statement_count;
    if let (Some(chosen), Some(context)) = (verdict.shown, context) {
        for (entry, stmt) in group.entries.iter_mut().zip(chosen) {
            let Some(stmt) = stmt else { continue };
            if let Some(((line, column), end)) =
                context.lines.span(entry.function, stmt, stmt + count - 1)
            {
                entry.start_line = line;
                entry.start_column = column;
                entry.end_line = end;
            }
        }
    }
}
