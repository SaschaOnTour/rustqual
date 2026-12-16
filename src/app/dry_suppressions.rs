use crate::findings::Suppression;

/// Trait for DRY finding groups that can be suppressed.
pub(crate) trait DrySuppressible {
    /// The `allow(dry, <target>)` name that silences this finding-kind.
    const TARGET: &'static str;
    fn set_suppressed(&mut self, val: bool);
    fn entry_locations(&self) -> Vec<(&str, usize)>;
    /// Whether the finding is silenced, given which of its entries carry the
    /// marker. By default one marker speaks for the whole group.
    fn excused_by(&self, marked: &[bool]) -> bool {
        marked.contains(&true)
    }
}

impl DrySuppressible for crate::adapters::analyzers::dry::functions::DuplicateGroup {
    const TARGET: &'static str = "duplicate";
    /// Two sides need the marker on every entry of one side: otherwise an
    /// allow for two identical twins would also hide a third, unmarked
    /// function that merely resembles them.
    fn excused_by(&self, marked: &[bool]) -> bool {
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
    fn set_suppressed(&mut self, val: bool) {
        self.suppressed = val;
    }
    fn entry_locations(&self) -> Vec<(&str, usize)> {
        self.entries
            .iter()
            .map(|e| (e.file.as_str(), e.line))
            .collect()
    }
}

impl DrySuppressible for crate::adapters::analyzers::dry::match_patterns::RepeatedMatchGroup {
    const TARGET: &'static str = "repeated_matches";
    fn set_suppressed(&mut self, val: bool) {
        self.suppressed = val;
    }
    fn entry_locations(&self) -> Vec<(&str, usize)> {
        self.entries
            .iter()
            .map(|e| (e.file.as_str(), e.line))
            .collect()
    }
}

impl DrySuppressible for crate::adapters::analyzers::dry::fragments::FragmentGroup {
    const TARGET: &'static str = "fragment";
    /// Every pair of places in different functions must have a marked end, so
    /// all unmarked places must lie in one function.
    fn excused_by(&self, marked: &[bool]) -> bool {
        let mut unmarked = self
            .entries
            .iter()
            .zip(marked)
            .filter(|(_, marked)| !**marked)
            .map(|(e, _)| e.function);
        let first = unmarked.next();
        marked.contains(&true) && unmarked.all(|function| Some(function) == first)
    }
    fn set_suppressed(&mut self, val: bool) {
        self.suppressed = val;
    }
    fn entry_locations(&self) -> Vec<(&str, usize)> {
        self.entries
            .iter()
            .map(|e| (e.file.as_str(), e.start_line))
            .collect()
    }
}

impl DrySuppressible for crate::adapters::analyzers::dry::boilerplate::BoilerplateFind {
    const TARGET: &'static str = "boilerplate";
    fn set_suppressed(&mut self, val: bool) {
        self.suppressed = val;
    }
    fn entry_locations(&self) -> Vec<(&str, usize)> {
        vec![(self.file.as_str(), self.line)]
    }
}

/// Whether a `qual:allow(dry, <target>)` marker sits on the item at `file:line`.
/// Operation: window lookup, no own calls.
fn is_allowed(
    suppression_lines: &std::collections::HashMap<String, Vec<Suppression>>,
    target: &str,
    file: &str,
    line: usize,
) -> bool {
    suppression_lines.get(file).is_some_and(|sups| {
        sups.iter().any(|sup| {
            crate::findings::is_within_window(sup.line, line)
                && sup.suppresses(crate::findings::Dimension::Dry, target, None)
        })
    })
}

/// Mark DRY finding groups as suppressed by `// qual:allow(dry, …)`. How many
/// entries need the marker is each finding kind's call: see `excused_by`.
/// Operation: iterates groups, lookup hidden in a closure.
pub(crate) fn mark_dry_suppressions<T: DrySuppressible>(
    groups: &mut [T],
    suppression_lines: &std::collections::HashMap<String, Vec<Suppression>>,
) {
    let allowed = |file: &str, line: usize| is_allowed(suppression_lines, T::TARGET, file, line);
    groups.iter_mut().for_each(|g| {
        let marked: Vec<bool> = g
            .entry_locations()
            .into_iter()
            .map(|(file, line)| allowed(file, line))
            .collect();
        let suppressed = g.excused_by(&marked);
        g.set_suppressed(suppressed);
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
    inverse_lines: &std::collections::HashMap<String, Vec<(usize, String)>>,
    suppression_lines: &std::collections::HashMap<String, Vec<Suppression>>,
) {
    use crate::adapters::analyzers::dry::functions::{DuplicateEntry, DuplicateKind};
    let window = crate::findings::ANNOTATION_WINDOW;
    let allowed = |e: &DuplicateEntry| is_allowed(suppression_lines, "duplicate", &e.file, e.line);
    let links = |from: &DuplicateEntry, others: &[DuplicateEntry], to: &DuplicateEntry| {
        inverse_lines.get(&from.file).is_some_and(|inv| {
            inv.iter().any(|(line, target)| {
                let in_window = *line <= from.line && from.line - line <= window;
                let fits = |e: &&DuplicateEntry| {
                    !std::ptr::eq(*e, from) && (e.name == *target || e.qualified_name == *target)
                };
                let mut fitting = others.iter().filter(fits);
                let unique = fitting.next().filter(|_| fitting.next().is_none());
                in_window && unique.is_some_and(|e| std::ptr::eq(e, to))
            })
        })
    };
    groups.iter_mut().filter(|g| !g.suppressed).for_each(|g| {
        let entries = g.entries.as_slice();
        g.suppressed = match g.kind {
            DuplicateKind::Exact => entries
                .iter()
                .any(|from| entries.iter().any(|to| links(from, entries, to))),
            DuplicateKind::NearDuplicate { first_side, .. } => {
                let (left, right) = entries.split_at(first_side);
                left.iter().all(|a| {
                    right.iter().all(|b| {
                        allowed(a) || allowed(b) || links(a, right, b) || links(b, left, a)
                    })
                })
            }
        };
    });
}
