//! Where the nodes taken out stood, for the readers of a file's text.

use std::collections::HashMap;

use syn::spanned::Spanned;

/// A place in a file: line (from 1) and column (in characters), as syn and
/// proc_macro2 count.
pub(crate) type Place = (usize, usize);

/// Where a node starts and ends.
pub(crate) type Extent = (Place, Place);

/// Where `node` stands.
/// Operation: span reading.
pub(super) fn extent_of(node: &impl Spanned) -> Extent {
    let span = node.span();
    let (start, end) = (span.start(), span.end());
    ((start.line, start.column), (end.line, end.column))
}

/// What no build has, by file: where each node the pruning took out stood.
/// The text stays as it was; a reader of the text (the index's open places)
/// asks here whether a place it finds is gone.
#[derive(Debug, Default, Clone)]
pub(crate) struct AbsentCode {
    by_file: HashMap<String, Vec<Extent>>,
}

impl AbsentCode {
    /// With the extents `removed` from `path`.
    /// Operation: sort and keep.
    pub(super) fn add(&mut self, path: &str, mut removed: Vec<Extent>) {
        removed.sort_unstable();
        self.by_file.insert(path.to_string(), removed);
    }

    /// Where the nodes taken out of `path` stood, sorted by where they start.
    /// Operation: lookup.
    pub(crate) fn extents(&self, path: &str) -> &[Extent] {
        self.by_file.get(path).map_or(&[], Vec::as_slice)
    }

    /// Whether what starts at `place` in `path` was taken out.
    /// Operation: a binary search over the sorted extents, then a walk back.
    pub(crate) fn holds(&self, path: &str, place: Place) -> bool {
        let Some(removed) = self.by_file.get(path) else {
            return false;
        };
        let begun = removed.partition_point(|(start, _)| *start <= place);
        removed[..begun].iter().any(|(_, end)| place < *end)
    }
}
