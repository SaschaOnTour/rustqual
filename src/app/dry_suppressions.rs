use super::fragment_marks::{self, Marks};
use crate::domain::MarkerSpot;
use crate::findings::Suppression;

/// Trait for DRY finding groups that can be suppressed.
pub(crate) trait DrySuppressible {
    /// The `allow(dry, <target>)` name that silences this finding-kind.
    const TARGET: &'static str;
    /// Where each entry stands: file, line and, if known, 0-based column.
    fn entry_locations(&self) -> Vec<(&str, usize, Option<usize>)>;
    /// Whether the finding is silenced, given which of its entries carry the
    /// marker. By default one marker speaks for the whole group.
    fn excused_by(&self, marked: &[bool], _marks: &Marks) -> bool {
        marked.contains(&true)
    }
    /// Decide the finding from its markers: `suppressed` is what
    /// `excused_by` says, unless the finding weighs its markers itself.
    fn settle(&mut self, marked: &[bool], marks: &Marks);
}

impl DrySuppressible for crate::adapters::analyzers::dry::functions::DuplicateGroup {
    const TARGET: &'static str = "duplicate";
    /// Two sides need the marker on every entry of one side: otherwise an
    /// allow for two identical twins would also hide a third, unmarked
    /// function that merely resembles them.
    fn excused_by(&self, marked: &[bool], _marks: &Marks) -> bool {
        match self.kind {
            crate::adapters::analyzers::dry::functions::DuplicateKind::NearDuplicate {
                first_side,
                ..
            } => {
                let (left, right) = marked.split_at(first_side);
                [left, right]
                    .iter()
                    .any(|side| !side.is_empty() && !side.contains(&false))
            }
            crate::adapters::analyzers::dry::functions::DuplicateKind::Exact => {
                marked.contains(&true)
            }
        }
    }
    fn settle(&mut self, marked: &[bool], marks: &Marks) {
        self.suppressed = self.excused_by(marked, marks);
    }
    fn entry_locations(&self) -> Vec<(&str, usize, Option<usize>)> {
        self.entries
            .iter()
            .map(|e| (e.file.as_str(), e.line, Some(e.column)))
            .collect()
    }
}

impl DrySuppressible for crate::adapters::analyzers::dry::match_patterns::RepeatedMatchGroup {
    const TARGET: &'static str = "repeated_matches";
    fn settle(&mut self, marked: &[bool], marks: &Marks) {
        self.suppressed = self.excused_by(marked, marks);
    }
    fn entry_locations(&self) -> Vec<(&str, usize, Option<usize>)> {
        self.entries
            .iter()
            .map(|e| (e.file.as_str(), e.line, Some(e.column)))
            .collect()
    }
}

impl DrySuppressible for crate::adapters::analyzers::dry::fragments::FragmentGroup {
    const TARGET: &'static str = "fragment";
    fn settle(&mut self, _marked: &[bool], marks: &Marks) {
        let verdict = fragment_marks::judge(self, marks);
        fragment_marks::settle(self, verdict);
    }
    fn entry_locations(&self) -> Vec<(&str, usize, Option<usize>)> {
        self.entries
            .iter()
            .map(|e| (e.file.as_str(), e.start_line, Some(e.start_column)))
            .collect()
    }
}

impl DrySuppressible for crate::adapters::analyzers::dry::boilerplate::BoilerplateFind {
    const TARGET: &'static str = "boilerplate";
    fn settle(&mut self, marked: &[bool], marks: &Marks) {
        self.suppressed = self.excused_by(marked, marks);
    }
    fn entry_locations(&self) -> Vec<(&str, usize, Option<usize>)> {
        vec![(self.file.as_str(), self.line, self.function_column)]
    }
}

/// The line of the `qual:allow(dry, <target>)` marker that sits on the item at
/// `file:line`, if any: the nearest one within the annotation window.
/// Operation: window lookup, no own calls.
fn marker_line(
    suppression_lines: &std::collections::HashMap<String, Vec<Suppression>>,
    target: &str,
    file: &str,
    (line, column): (usize, Option<usize>),
) -> Option<usize> {
    suppression_lines
        .get(file)?
        .iter()
        .fold(None, |nearest, sup| {
            let hits = sup
                .spot
                .reaches(line, column, crate::findings::ANNOTATION_WINDOW)
                && sup.suppresses(crate::findings::Dimension::Dry, target, None);
            if hits {
                nearest.max(Some(sup.spot.line))
            } else {
                nearest
            }
        })
}

/// Whether a `qual:allow(dry, <target>)` marker sits on the item at `file`
/// and `(line, column)`.
/// Operation: window lookup, no own calls.
fn is_allowed(
    suppression_lines: &std::collections::HashMap<String, Vec<Suppression>>,
    target: &str,
    file: &str,
    at: (usize, Option<usize>),
) -> bool {
    marker_line(suppression_lines, target, file, at).is_some()
}

/// Whether `file` holds a `qual:allow(dry, <target>)` marker anywhere.
/// Operation: lookup, no own calls.
fn has_marker(
    suppression_lines: &std::collections::HashMap<String, Vec<Suppression>>,
    target: &str,
    file: &str,
) -> bool {
    suppression_lines.get(file).is_some_and(|sups| {
        sups.iter()
            .any(|sup| sup.suppresses(crate::findings::Dimension::Dry, target, None))
    })
}

/// Mark DRY finding groups as suppressed by `// qual:allow(dry, …)`. How many
/// entries need the marker is each finding kind's call: see `excused_by`.
/// Operation: iterates groups, lookup hidden in a closure.
pub(crate) fn mark_dry_suppressions<T: DrySuppressible>(
    groups: &mut [T],
    suppression_lines: &std::collections::HashMap<String, Vec<Suppression>>,
) {
    let allowed = |file: &str, at| is_allowed(suppression_lines, T::TARGET, file, at);
    let anywhere = |file: &str| has_marker(suppression_lines, T::TARGET, file);
    let at = |file: &str, (line, column): (usize, usize)| {
        marker_line(suppression_lines, T::TARGET, file, (line, Some(column)))
    };
    let marks = Marks::new(&at, &anywhere);
    groups.iter_mut().for_each(|g| {
        let marked: Vec<bool> = g
            .entry_locations()
            .into_iter()
            .map(|(file, line, column)| allowed(file, (line, column)))
            .collect();
        g.settle(&marked, &marks);
    });
}

/// Mark duplicate groups as suppressed by `// qual:inverse(fn)`.
///
/// A marker links its function to the one *other* function its target names; a
/// target that fits several links none, because it cannot say which is meant.
/// An exact group needs one link. A near-duplicate finding needs every pair
/// across its two sides excused, by a link in either direction or by a
/// `qual:allow` on either function: a link to one function says nothing about
/// that function's exact copies.
/// Operation: pairwise check over the entries, lookups hidden in closures.
pub(super) fn mark_inverse_suppressions(
    groups: &mut [crate::adapters::analyzers::dry::functions::DuplicateGroup],
    inverse_lines: &std::collections::HashMap<String, Vec<(MarkerSpot, String)>>,
    suppression_lines: &std::collections::HashMap<String, Vec<Suppression>>,
) {
    use crate::adapters::analyzers::dry::functions::{DuplicateEntry, DuplicateKind};
    let allowed = |e: &DuplicateEntry| {
        is_allowed(
            suppression_lines,
            "duplicate",
            &e.file,
            (e.line, Some(e.column)),
        )
    };
    // The functions of `others` that `from`'s markers name, each unambiguously.
    // Markers out of `from`'s window are skipped before anything is searched,
    // so unrelated markers cost nothing per group.
    let targets = |from: &DuplicateEntry,
                   others: &[DuplicateEntry]|
     -> Vec<*const DuplicateEntry> {
        let window = crate::findings::ANNOTATION_WINDOW;
        let markers = inverse_lines.get(&from.file).map_or(&[][..], Vec::as_slice);
        markers
            .iter()
            .filter(|(spot, _)| spot.names(from.line, Some(from.column), window))
            .filter_map(|(_, target)| {
                let fits = |e: &&DuplicateEntry| {
                    !std::ptr::eq(*e, from) && (e.name == *target || e.qualified_name == *target)
                };
                let mut fitting = others.iter().filter(fits);
                fitting.next().filter(|_| fitting.next().is_none())
            })
            .map(|e| e as *const DuplicateEntry)
            .collect()
    };
    groups.iter_mut().filter(|g| !g.suppressed).for_each(|g| {
        let entries = g.entries.as_slice();
        g.suppressed = match g.kind {
            DuplicateKind::Exact => entries
                .iter()
                .any(|from| !targets(from, entries).is_empty()),
            DuplicateKind::NearDuplicate { first_side, .. } => {
                let (left, right) = entries.split_at(first_side);
                let forward: Vec<_> = left.iter().map(|a| targets(a, right)).collect();
                let backward: Vec<_> = right.iter().map(|b| targets(b, left)).collect();
                left.iter().zip(&forward).all(|(a, to_right)| {
                    right.iter().zip(&backward).all(|(b, to_left)| {
                        allowed(a)
                            || allowed(b)
                            || to_right.contains(&(b as *const DuplicateEntry))
                            || to_left.contains(&(a as *const DuplicateEntry))
                    })
                })
            }
        };
    });
}
