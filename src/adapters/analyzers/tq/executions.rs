//! How often each function of a coverage report ran: a run is placed by
//! where it starts alone, whatever its symbol says.

use std::collections::HashMap;

use crate::adapters::analyzers::iosp::FunctionAnalysis;

use super::llvm_json::{add, FileCoverage};

/// Where a function's name stands: file, line, 0-based column.
pub(crate) type Place = (String, usize, usize);

/// A line and a 0-based column.
type Position = (usize, usize);

/// An analysed function, as a report can place it.
#[derive(Debug, Clone)]
pub(crate) struct Declared {
    /// Where its header starts (`pub`, `fn`): line, 0-based column. rustc
    /// records the function there.
    pub(crate) start: Position,
    /// Where its body's `{` stands: a macro that wraps the body
    /// (`#[async_trait]`) has rustc record the function there.
    pub(crate) body: Position,
}

/// The runs of a report's file, each at the line and 0-based column where
/// its function starts (the instances of a generic function already added
/// up there).
#[derive(Debug, Default)]
pub(crate) struct Executions {
    /// `None` where the count cannot be read.
    placed: Vec<(Position, Option<u64>)>,
}

impl Executions {
    /// Operation: one pass over the runs.
    pub(crate) fn of(data: &FileCoverage) -> Self {
        let placed = data
            .functions
            .iter()
            .map(|((line, column), hits)| ((*line, column.saturating_sub(1)), *hits))
            .collect();
        Self { placed }
    }

    /// How often each of `functions` (the analysed functions of the file)
    /// ran, in their order. A run is the function's whose header-to-`{`
    /// span holds where it starts, the innermost one where spans nest (an
    /// `impl` in a signature's `const` block). `None` where no run is a
    /// function's, or one of its runs has a count that cannot be read: no
    /// measurement is invented for it.
    /// Operation: placement, own calls in the closure.
    pub(crate) fn runs_of(&self, functions: &[Declared]) -> Vec<Option<u64>> {
        // Outer `None`: no run yet; inner `None`: a run of unknown count.
        let mut runs: Vec<Option<Option<u64>>> = vec![None; functions.len()];
        let spans = Spans::of(functions);
        self.placed.iter().for_each(|(at, hits)| {
            if let Some(i) = spans.innermost(*at) {
                add(runs[i].get_or_insert(Some(0)), *hits);
            }
        });
        runs.into_iter().map(Option::flatten).collect()
    }
}

/// The header-to-`{` spans of a file's functions, sorted by where they
/// start, so the one holding a position is found by a binary search.
struct Spans {
    /// (start, `{`, index into the functions), by start.
    sorted: Vec<(Position, Position, usize)>,
    /// The farthest `{` of the spans up to each one: no span at or before
    /// it reaches a position behind that.
    reach: Vec<Position>,
}

impl Spans {
    /// Operation: sort and a running maximum.
    fn of(functions: &[Declared]) -> Self {
        let mut sorted: Vec<_> = functions
            .iter()
            .enumerate()
            .map(|(i, f)| (f.start, f.body, i))
            .collect();
        sorted.sort_unstable();
        let reach = sorted
            .iter()
            .scan((0, 0), |far, (_, body, _)| {
                *far = (*far).max(*body);
                Some(*far)
            })
            .collect();
        Self { sorted, reach }
    }

    /// The function whose span holds `at` and starts last: the innermost.
    /// Operation: binary search, then a walk back bounded by `reach`.
    fn innermost(&self, at: Position) -> Option<usize> {
        let end = self.sorted.partition_point(|(start, _, _)| *start <= at);
        (0..end)
            .rev()
            .take_while(|j| self.reach[*j] >= at)
            .find(|j| self.sorted[*j].1 >= at)
            .map(|j| self.sorted[j].2)
    }
}

/// How often each analysed function ran, by where its name stands, for the
/// functions the report has a run of. Built once per analysis: TQ-003,
/// TQ-004 and TQ-005 read this one map, so they cannot disagree about which
/// function a run is.
/// Operation: grouping by file, one placement per file, own calls in
/// closures.
pub(crate) fn runs_by_place(
    all_results: &[FunctionAnalysis],
    report: &HashMap<String, FileCoverage>,
) -> HashMap<Place, u64> {
    let mut by_file: HashMap<&str, Vec<&FunctionAnalysis>> = HashMap::new();
    all_results
        .iter()
        .for_each(|fa| by_file.entry(fa.file.as_str()).or_default().push(fa));
    let declared = |fa: &&FunctionAnalysis| Declared {
        start: fa.header,
        body: fa.body,
    };
    let place = |fa: &FunctionAnalysis| (fa.file.clone(), fa.line, fa.column);
    by_file
        .into_iter()
        .filter_map(|(file, functions)| Some((report.get(file)?, functions)))
        .flat_map(|(data, functions)| {
            let declared: Vec<Declared> = functions.iter().map(declared).collect();
            let runs = Executions::of(data).runs_of(&declared);
            let ran = functions.into_iter().zip(runs);
            ran.filter_map(|(fa, hits)| Some((place(fa), hits?)))
                .collect::<Vec<_>>()
        })
        .collect()
}
