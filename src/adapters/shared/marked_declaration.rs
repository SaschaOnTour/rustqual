//! Attaching the bare markers (`// qual:api`, `// qual:test_helper`) to a
//! declaration.
//!
//! Both DRY-002 (functions) and DRY-006 (types and constants) attach markers by
//! the same rule, and the stale-marker check judges the result. If the three
//! ever disagreed, a working marker would be reported stale — so the rule lives
//! in one place and both declaration kinds go through it.

use std::collections::HashMap;

use crate::domain::MarkerSpot;
use crate::findings::ANNOTATION_WINDOW;

/// The markers of one kind per file, as collected from the source.
pub(crate) type MarkerLines = HashMap<String, Vec<MarkerSpot>>;

/// The marker that stands above the item whose name is at `file:line:column`
/// (0-based column, if known): the nearest, if there are several.
/// Operation: lookup with a filter, no own calls.
pub(crate) fn marker_of(
    markers: &MarkerLines,
    file: &str,
    (line, column): (usize, Option<usize>),
) -> Option<usize> {
    let of_item = |spot: &&MarkerSpot| spot.names(line, column, ANNOTATION_WINDOW);
    let spots = markers.get(file)?.iter().filter(of_item);
    spots.map(|spot| spot.line).max()
}

/// A declaration the bare markers can attach to.
pub(crate) trait MarkedDeclaration {
    fn file(&self) -> &str;
    fn line(&self) -> usize;
    /// The 0-based column of the name.
    fn column(&self) -> usize;
}

/// Apply `mark` to every declaration a marker stands above.
/// Operation: iteration + lookup, own calls hidden in the closure.
pub(crate) fn mark_annotated<T: MarkedDeclaration>(
    declared: &mut [T],
    marker_lines: &MarkerLines,
    mark: fn(&mut T),
) {
    declared.iter_mut().for_each(|d| {
        if marker_of(marker_lines, d.file(), (d.line(), Some(d.column()))).is_some() {
            mark(d);
        }
    });
}

impl MarkedDeclaration for super::declared_function::DeclaredFunction {
    fn file(&self) -> &str {
        &self.file
    }
    fn line(&self) -> usize {
        self.line
    }
    fn column(&self) -> usize {
        self.column
    }
}

impl MarkedDeclaration for super::declared_type::DeclaredType {
    fn file(&self) -> &str {
        &self.file
    }
    fn line(&self) -> usize {
        self.line
    }
    fn column(&self) -> usize {
        self.column
    }
}

impl MarkedDeclaration for super::declared_field::DeclaredField {
    fn file(&self) -> &str {
        &self.file
    }
    fn line(&self) -> usize {
        self.line
    }
    fn column(&self) -> usize {
        self.column
    }
}
