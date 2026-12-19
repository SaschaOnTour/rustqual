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
    /// The last line it can reach: the end of the item.
    pub last: usize,
}

impl MarkerSpot {
    /// An annotation of which only the line is known.
    pub fn at(line: usize) -> Self {
        Self {
            line,
            start: line,
            header: line,
            last: usize::MAX,
        }
    }

    /// Whether a finding at `target` is within `window` lines of the annotation
    /// and in the same item. It may be at something inside: a trivial `From` is
    /// reported at its method, and the annotation stands above the `impl`.
    /// Operation: line arithmetic, no own calls.
    pub fn reaches(&self, target: usize, window: usize) -> bool {
        let below = target.saturating_sub(self.header);
        let distance = target.min(self.start).saturating_sub(self.line) + below;
        (self.line..=self.last).contains(&target) && distance <= window
    }

    /// Whether the item declared at `target` is the one the annotation stands
    /// above, at most `window` lines away.
    /// Operation: line arithmetic, no own calls.
    pub fn names(&self, target: usize, window: usize) -> bool {
        let gap = self.start.saturating_sub(self.line);
        (self.start..=self.header).contains(&target) && gap <= window
    }
}
