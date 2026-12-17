//! The places a fragment group stands for, and how they relate.
//!
//! A group lists one place per non-overlapping start. Starts folded into a
//! place by overlap are not stored (a long run of alike statements would make
//! that quadratic); they are found again here, by comparing whole runs of
//! window hashes. Everything about *where* fragments are lives in this file;
//! what a marker makes of it is the application's business.

use super::fragments::FragmentGroup;

/// One start of a fragment: an entry of the group and a statement in it.
#[derive(Clone, Copy)]
pub struct Place {
    pub entry: usize,
    pub function: usize,
    pub stmt: usize,
}

impl FragmentGroup {
    /// Every start the entries stand for: the first, and each later one
    /// folded into it that begins the same run of windows.
    /// Operation: range filter over the window hashes.
    pub fn places(&self) -> Vec<Place> {
        let context = self.context.as_deref();
        let windows = context.map_or(0, |c| c.windows.windows_in(self.statement_count));
        let folded = |function: usize, from: usize, last: Option<usize>| -> Vec<usize> {
            let same = |s: &usize| {
                context.is_some_and(|c| c.windows.same_run(function, *s, from, windows))
            };
            last.map_or_else(Vec::new, |to| (from + 1..=to).filter(same).collect())
        };
        self.entries
            .iter()
            .enumerate()
            .flat_map(|(entry, e)| {
                let first = e.first_stmt;
                std::iter::once(first)
                    .chain(folded(e.function, first, e.overlap_stmt))
                    .map(move |stmt| Place {
                        entry,
                        function: e.function,
                        stmt,
                    })
            })
            .collect()
    }

    /// Whether the windows behind both places agree for `steps` statements:
    /// the pair belongs to one run that began that far back.
    /// Operation: walk back along the diagonal.
    pub fn run_agrees(&self, x: Place, y: Place, steps: usize) -> bool {
        self.context.as_deref().is_some_and(|c| {
            steps <= x.stmt.min(y.stmt)
                && (1..=steps).all(|i| {
                    let hash = c.windows.hash(x.function, x.stmt - i);
                    hash.is_some() && hash == c.windows.hash(y.function, y.stmt - i)
                })
        })
    }

    /// Whether a longer fragment holds both places: it reports the pair.
    /// Operation: region lookup.
    pub fn owns_pair(&self, x: Place, y: Place) -> bool {
        self.context.as_deref().is_some_and(|c| {
            c.regions.shared(
                (x.function, x.stmt),
                (y.function, y.stmt),
                self.statement_count,
            )
        })
    }

    /// Whether every pair of places in different functions is owned by a
    /// longer fragment, so this group adds nothing.
    ///
    /// Only the first and the last start of a place are asked, not every one
    /// `places` would find: this runs for every group before suppression, and
    /// verifying each folded start would cost a run of window comparisons per
    /// start. A start between two owned ones lies in the same stretch, so the
    /// same longer fragment holds it.
    /// Operation: pair search with early exit.
    pub(super) fn is_owned_by_longer_fragments(&self) -> bool {
        let places: Vec<Place> = self
            .entries
            .iter()
            .enumerate()
            .flat_map(|(entry, e)| {
                let starts = [Some(e.first_stmt), e.overlap_stmt];
                starts.into_iter().flatten().map(move |stmt| Place {
                    entry,
                    function: e.function,
                    stmt,
                })
            })
            .collect();
        places.iter().enumerate().all(|(i, x)| {
            places[i + 1..]
                .iter()
                .all(|y| x.function == y.function || self.owns_pair(*x, *y))
        })
    }
}
