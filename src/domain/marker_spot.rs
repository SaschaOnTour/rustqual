//! Where an annotation stands and what it stands above.

/// The place of one annotation. It belongs to the item directly below its
/// comment block and reaches none after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarkerSpot {
    /// The last line of the comment block the annotation is in.
    pub line: usize,
    /// Where what follows of the item begins, its doc comment included, or the
    /// first line of code below the annotation.
    pub start: usize,
    /// The line of the item's name. Attributes before it do not count towards
    /// a window, however many there are.
    pub header: usize,
    /// The 0-based column of the item's name, in characters: another item may
    /// stand on the same line.
    pub header_column: Option<usize>,
    /// The last line it can reach: the end of the item.
    pub last: usize,
    /// The column on `last` where the item ends: what stands behind it on the
    /// same line is another item.
    pub end_column: Option<usize>,
    /// The first and last line of the first item with functions of its own
    /// declared in a body inside it, a function in a function: that one is an
    /// item of its own. What follows it is the marked item's again.
    pub inner_item: Option<(usize, usize)>,
}

impl MarkerSpot {
    /// An annotation of which only the line is known.
    pub fn at(line: usize) -> Self {
        Self {
            line,
            start: line,
            header: line,
            header_column: None,
            last: usize::MAX,
            end_column: None,
            inner_item: None,
        }
    }

    /// Whether a finding at `target` is within `window` lines of the annotation
    /// and in the same item. It may be at something inside: a trivial `From` is
    /// reported at its method, and the annotation stands above the `impl`.
    /// `column` is where on its line the finding stands, if known: on the
    /// item's last line, what stands behind the item is another one.
    /// Operation: line arithmetic, no own calls.
    pub fn reaches(&self, target: usize, column: Option<usize>, window: usize) -> bool {
        let below = target.saturating_sub(self.header);
        let distance = target.min(self.start).saturating_sub(self.line) + below;
        let behind = match (column, self.end_column) {
            (Some(column), Some(end)) => target == self.last && column >= end,
            _ => false,
        };
        let inside_another = self
            .inner_item
            .is_some_and(|(first, last)| (first..=last).contains(&target));
        (self.line..=self.last).contains(&target)
            && distance <= window
            && !behind
            && !inside_another
    }

    /// Whether the item declared at `target` is the one the annotation stands
    /// above, at most `window` lines away. `column`, if known, is where the
    /// declaration's name stands: another item may be on the same line.
    /// Operation: line arithmetic, no own calls.
    pub fn names(&self, target: usize, column: Option<usize>, window: usize) -> bool {
        let gap = self.start.saturating_sub(self.line);
        let other = match (column, self.header_column) {
            (Some(column), Some(header)) => target == self.header && column != header,
            _ => false,
        };
        (self.start..=self.header).contains(&target) && gap <= window && !other
    }
}
