//! What a suppression needs to see beyond one fragment group.

/// What a suppression needs to see beyond the group, shared by all groups of
/// a run. Three independent lookups, each with its own type.
#[derive(Debug, Default)]
pub struct FragmentContext {
    /// Window hashes: where a run of matching windows begins and ends.
    pub windows: WindowIndex,
    /// Where every statement stands.
    pub lines: StmtLines,
    /// Where each fragment spreads.
    pub regions: Regions,
}

/// Hash of the window starting at each statement of each function.
#[derive(Debug, Default)]
pub struct WindowIndex {
    pub(super) hashes: std::collections::HashMap<(usize, usize), u64>,
    /// Statements per window.
    pub(super) window_size: usize,
}

impl WindowIndex {
    /// Hash of the window starting at statement `stmt` of function `function`.
    pub fn hash(&self, function: usize, stmt: usize) -> Option<u64> {
        self.hashes.get(&(function, stmt)).copied()
    }

    /// Windows per fragment of `statements` statements.
    pub fn windows_in(&self, statements: usize) -> usize {
        (statements + 1).saturating_sub(self.window_size)
    }

    /// Whether `windows` windows from `a` and from `b` of `function` agree.
    pub fn same_run(&self, function: usize, a: usize, b: usize, windows: usize) -> bool {
        (0..windows).all(|i| {
            let first = self.hash(function, a + i);
            first.is_some() && first == self.hash(function, b + i)
        })
    }
}

/// Where a statement stands: the line and 0-based column it starts at, and
/// the line it ends on. Another item may stand before it on its first line.
#[derive(Debug, Clone, Copy, Default)]
pub struct StmtSpan {
    pub start: (usize, usize),
    pub end_line: usize,
}

/// Where each statement of each function stands.
#[derive(Debug, Default)]
pub struct StmtLines(pub(super) Vec<Vec<StmtSpan>>);

impl StmtLines {
    /// Where statements `from..=to` of function `function` start, and the
    /// line they end on.
    pub fn span(&self, function: usize, from: usize, to: usize) -> Option<((usize, usize), usize)> {
        let spans = self.0.get(function)?;
        Some((spans.get(from)?.start, spans.get(to)?.end_line))
    }

    /// How many statements function `function` has.
    pub fn statements(&self, function: usize) -> usize {
        self.0.get(function).map_or(0, Vec::len)
    }

    /// Line and column statement `stmt` of function `function` starts at.
    pub fn start(&self, function: usize, stmt: usize) -> Option<(usize, usize)> {
        self.0.get(function)?.get(stmt).map(|s| s.start)
    }
}

/// The stretches of each function that fragments cover, overlap included.
#[derive(Debug, Default)]
pub struct Regions(pub(super) std::collections::HashMap<usize, Vec<Region>>);

#[derive(Debug, Clone, Copy)]
pub(super) struct Region {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) group: usize,
    pub(super) count: usize,
}

impl Regions {
    /// Whether some fragment longer than `count` statements covers both
    /// places: it is then that fragment's pair, not this one's.
    pub fn shared(&self, x: (usize, usize), y: (usize, usize), count: usize) -> bool {
        let inside = |(function, start): (usize, usize)| -> Vec<usize> {
            self.0.get(&function).map_or_else(Vec::new, |regions| {
                regions
                    .iter()
                    .filter(|r| r.count > count && r.start <= start && start + count <= r.end)
                    .map(|r| r.group)
                    .collect()
            })
        };
        let around_y = inside(y);
        inside(x).iter().any(|group| around_y.contains(group))
    }
}
