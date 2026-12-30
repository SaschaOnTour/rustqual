//! How often each function of a coverage report ran, told apart from its
//! namesakes by where it starts: a JSON export's runs by their position
//! alone, lcov's by symbol and line.

use std::collections::HashMap;

use crate::adapters::analyzers::iosp::{FunctionAnalysis, Symbol};

use super::lcov::LcovFileData;
use super::symbols::run_key;

/// One lcov run: the line its function starts on, if the report says, and
/// how often it ran.
#[derive(Debug, Clone)]
struct Run {
    line: Option<usize>,
    hits: u64,
}

/// Where a function's name stands: file, line, 0-based column.
pub(crate) type Place = (String, usize, usize);

/// A line and a 0-based column.
type Position = (usize, usize);

/// An analysed function, as a report can place it.
#[derive(Debug, Clone)]
pub(crate) struct Declared {
    /// The key its lcov runs are filed under (`symbols::run_key`): its name
    /// unrawed, behind `@` where `#[no_mangle]` makes it a linker symbol;
    /// none where `#[export_name]` gives it a symbol that may spell
    /// anything (`r#q`, another function's name), so no lcov run is its.
    pub(crate) key: Option<String>,
    /// Where its header starts (`pub`, `fn`): line, 0-based column. rustc
    /// records the function there.
    pub(crate) start: Position,
    /// Where its body's `{` stands: a macro that wraps the body
    /// (`#[async_trait]`) has rustc record the function there.
    pub(crate) body: Position,
}

impl Declared {
    /// Whether a run recorded at `line` may be this function's.
    /// Operation: range test.
    fn spans(&self, line: usize) -> bool {
        (self.start.0..=self.body.0).contains(&line)
    }
}

/// The executions of a report's file: the runs it places by line and
/// 0-based column (a JSON export), and the others by symbol (lcov), every
/// monomorphisation of a function a symbol of its own.
#[derive(Debug, Default)]
pub(crate) struct Executions {
    placed: Vec<(Position, u64)>,
    by_key: HashMap<String, Vec<Run>>,
}

impl Executions {
    /// Operation: one pass over the symbols, own call in the closure.
    pub(crate) fn of(data: &LcovFileData) -> Self {
        let key_of = |symbol: &str| run_key(symbol);
        let mut executions = Self::default();
        data.functions
            .iter()
            .for_each(|((symbol, line, column), hits)| match (line, column) {
                (Some(line), Some(column)) => {
                    let at = (*line, column.saturating_sub(1));
                    executions.placed.push((at, *hits));
                }
                _ => {
                    let run = Run {
                        line: *line,
                        hits: *hits,
                    };
                    if let Some(key) = key_of(symbol) {
                        executions.by_key.entry(key).or_default().push(run);
                    }
                }
            });
        executions
    }

    /// How often each of `functions` (the analysed functions of the file)
    /// ran, in their order. A run of a JSON export is the function's whose
    /// header-to-`{` span holds where it starts, the innermost one where
    /// spans nest (an `impl` in a signature's `const` block), whatever its
    /// symbol says. A run of lcov, which gives a line only, is the
    /// function's whose key it has, where its line lies in the function's
    /// span and in no namesake's of the file; one without a line where there
    /// is no namesake. `None` where no run is a function's: no measurement
    /// is invented for it.
    /// Operation: placement, then lookups, own calls in closures.
    pub(crate) fn runs_of(&self, functions: &[Declared]) -> Vec<Option<u64>> {
        let mut runs: Vec<Option<u64>> = vec![None; functions.len()];
        let spans = Spans::of(functions);
        self.placed.iter().for_each(|(at, hits)| {
            if let Some(i) = spans.innermost(*at) {
                *runs[i].get_or_insert(0) += hits;
            }
        });
        let mut namesakes: HashMap<&str, Vec<usize>> = HashMap::new();
        functions
            .iter()
            .enumerate()
            .filter_map(|(i, f)| Some((i, f.key.as_deref()?)))
            .for_each(|(i, key)| namesakes.entry(key).or_default().push(i));
        let named = |i: usize| {
            let me = &functions[i];
            let key = me.key.as_deref()?;
            let rivals = namesakes[key].iter().filter(|j| **j != i);
            let rivals: Vec<&Declared> = rivals.map(|j| &functions[*j]).collect();
            let own = |run: &&Run| match run.line {
                Some(line) => me.spans(line) && !rivals.iter().any(|r| r.spans(line)),
                None => rivals.is_empty(),
            };
            let found: Vec<u64> = self
                .by_key
                .get(key)
                .into_iter()
                .flatten()
                .filter(own)
                .map(|r| r.hits)
                .collect();
            (!found.is_empty()).then(|| found.iter().sum::<u64>())
        };
        (0..functions.len()).for_each(|i| {
            if let Some(hits) = named(i) {
                *runs[i].get_or_insert(0) += hits;
            }
        });
        runs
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

/// How an analysed function can be placed by a report.
/// Operation: projection.
fn declared(fa: &FunctionAnalysis) -> Declared {
    let name = fa.name.trim_start_matches("r#");
    let key = match fa.symbol {
        Symbol::Mangled => Some(name.to_string()),
        Symbol::Unmangled => Some(format!("@{name}")),
        Symbol::Exported => None,
    };
    Declared {
        key,
        start: fa.header,
        body: fa.body,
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
    report: &HashMap<String, LcovFileData>,
) -> HashMap<Place, u64> {
    let mut by_file: HashMap<&str, Vec<&FunctionAnalysis>> = HashMap::new();
    all_results
        .iter()
        .for_each(|fa| by_file.entry(fa.file.as_str()).or_default().push(fa));
    let as_declared = |fa: &&FunctionAnalysis| declared(fa);
    let place = |fa: &FunctionAnalysis| (fa.file.clone(), fa.line, fa.column);
    by_file
        .into_iter()
        .filter_map(|(file, functions)| Some((report.get(file)?, functions)))
        .flat_map(|(data, functions)| {
            let declared: Vec<Declared> = functions.iter().map(as_declared).collect();
            let runs = Executions::of(data).runs_of(&declared);
            let ran = functions.into_iter().zip(runs);
            ran.filter_map(|(fa, hits)| Some((place(fa), hits?)))
                .collect::<Vec<_>>()
        })
        .collect()
}
