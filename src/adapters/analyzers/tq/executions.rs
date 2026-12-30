//! How often each function of a coverage report ran, told apart from its
//! namesakes by where it starts: a JSON export's runs by their position
//! alone, lcov's by name and line.

use std::collections::HashMap;

use crate::adapters::analyzers::iosp::FunctionAnalysis;

use super::lcov::LcovFileData;
use super::symbols::function_name;

/// One function of a report: where it starts, as far as the report says,
/// and how often it ran.
#[derive(Debug, Clone)]
struct Run {
    line: Option<usize>,
    /// 1-based, as `llvm-cov` writes it; only a JSON export has one.
    column: Option<usize>,
    hits: u64,
}

/// Where a function's name stands: file, line, 0-based column.
pub(crate) type Place = (String, usize, usize);

/// An analysed function, as a report can place it.
#[derive(Debug, Clone)]
pub(crate) struct Declared {
    /// Where its header starts (`pub`, `fn`): line, 0-based column. rustc
    /// records the function there.
    pub(crate) start: (usize, usize),
    /// Where its body's `{` stands: a macro that wraps the body
    /// (`#[async_trait]`) has rustc record the function there.
    pub(crate) body: (usize, usize),
}

impl Declared {
    /// Whether a run recorded at `line` may be this function's.
    /// Operation: range test.
    fn spans(&self, line: usize) -> bool {
        (self.start.0..=self.body.0).contains(&line)
    }

    /// Whether a run starting at `line`, 1-based `column` lies between its
    /// header and its `{`, both included.
    /// Operation: range test.
    fn holds(&self, line: usize, column: usize) -> bool {
        let at = (line, column.saturating_sub(1));
        self.start <= at && at <= self.body
    }
}

/// The executions of a report's file: the runs it places by line and
/// column (a JSON export), and the others by function name (lcov), every
/// monomorphisation of a function a symbol of its own.
/// Built once per file, so asking for each function stays linear.
#[derive(Debug, Default)]
pub(crate) struct Executions {
    placed: Vec<Run>,
    by_name: HashMap<String, Vec<Run>>,
}

impl Executions {
    /// Operation: one pass over the symbols, own call in the closure.
    pub(crate) fn of(data: &LcovFileData) -> Self {
        let name_of = |symbol: &str| function_name(symbol);
        let mut executions = Self::default();
        data.functions
            .iter()
            .for_each(|((symbol, line, column), hits)| {
                let run = Run {
                    line: *line,
                    column: *column,
                    hits: *hits,
                };
                match (line, column, name_of(symbol)) {
                    (Some(_), Some(_), _) => executions.placed.push(run),
                    (_, _, Some(name)) => executions.by_name.entry(name).or_default().push(run),
                    _ => {}
                }
            });
        executions
    }

    /// How often the function `name` (as its symbol names it: unrawed,
    /// `#[export_name]`), declared as `me`, ran. `rivals` are the other
    /// analysed functions of that name in the file. A run of a JSON export
    /// is this one's where it starts between its header and its `{`,
    /// whatever its symbol says. A run of lcov, which gives a line only, is
    /// this one's where it has its name and its line lies on those lines and
    /// on no rival's; one without a line where there is no rival. `None`
    /// where no run is this function's: no measurement is invented for it.
    /// Operation: filtering, no own calls.
    pub(crate) fn of_function(
        &self,
        name: &str,
        me: &Declared,
        rivals: &[&Declared],
    ) -> Option<u64> {
        let placed = |run: &&Run| match (run.line, run.column) {
            (Some(line), Some(column)) => me.holds(line, column),
            _ => false,
        };
        let named = |run: &&Run| match run.line {
            Some(line) => me.spans(line) && !rivals.iter().any(|r| r.spans(line)),
            None => rivals.is_empty(),
        };
        let by_name = self.by_name.get(name.trim_start_matches("r#"));
        let found: Vec<&Run> = self
            .placed
            .iter()
            .filter(placed)
            .chain(by_name.into_iter().flatten().filter(named))
            .collect();
        (!found.is_empty()).then(|| found.iter().map(|r| r.hits).sum())
    }
}

/// How each analysed function can be placed by a report.
/// Operation: projection.
fn declared(fa: &FunctionAnalysis) -> Declared {
    Declared {
        start: fa.header,
        body: fa.body,
    }
}

/// The name a report knows a function by: `#[export_name]`'s, else its own
/// without `r#`.
/// Operation: lookup with a default.
fn symbol_name(fa: &FunctionAnalysis) -> &str {
    let own = fa.name.trim_start_matches("r#");
    fa.export_name.as_deref().unwrap_or(own)
}

/// A function of one name in one file: its line, column and header.
type Namesake = (usize, usize, Declared);

/// How often each analysed function ran, by where its name stands, for the
/// functions the report has a run of. TQ-003, TQ-004 and TQ-005 all read
/// this, so they cannot disagree about which function a run is.
/// Operation: one lookup per function, own calls in closures.
pub(crate) fn runs_by_place(
    all_results: &[FunctionAnalysis],
    report: &HashMap<String, LcovFileData>,
) -> HashMap<Place, u64> {
    let of = |data: &LcovFileData| Executions::of(data);
    let by_file: HashMap<&String, Executions> =
        report.iter().map(|(file, data)| (file, of(data))).collect();
    let as_placed = |fa: &FunctionAnalysis| declared(fa);
    fn named(fa: &FunctionAnalysis) -> (&str, &str) {
        (fa.file.as_str(), symbol_name(fa))
    }
    let mut namesakes: HashMap<(&str, &str), Vec<Namesake>> = HashMap::new();
    for fa in all_results {
        let entry = namesakes.entry(named(fa)).or_default();
        entry.push((fa.line, fa.column, as_placed(fa)));
    }
    all_results
        .iter()
        .filter_map(|fa| {
            let runs = by_file.get(&fa.file)?;
            let all = &namesakes[&named(fa)];
            let me = all
                .iter()
                .find(|(line, column, _)| (*line, *column) == (fa.line, fa.column))?;
            let rivals: Vec<&Declared> = all
                .iter()
                .filter(|(line, column, _)| (*line, *column) != (fa.line, fa.column))
                .map(|(_, _, d)| d)
                .collect();
            let hits = runs.of_function(symbol_name(fa), &me.2, &rivals)?;
            Some(((fa.file.clone(), fa.line, fa.column), hits))
        })
        .collect()
}
