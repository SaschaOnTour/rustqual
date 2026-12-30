//! How often each function of a coverage report ran, told apart from its
//! namesakes by where it starts, never by what its symbol spells.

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
    /// The lines its header spans, from its first word (`pub`, `fn`) to its
    /// name: rustc records the first, the analysis names the last.
    pub(crate) lines: (usize, usize),
    /// The 0-based column of its first word.
    pub(crate) column: usize,
}

impl Declared {
    /// Whether a run recorded at `line` may be this function's.
    /// Operation: range test.
    fn spans(&self, line: usize) -> bool {
        (self.lines.0..=self.lines.1).contains(&line)
    }
}

/// The executions of a report's file, by function name: every
/// monomorphisation of a function is one symbol, and all of them count.
/// Built once per file, so asking for each function stays linear.
#[derive(Debug, Default)]
pub(crate) struct Executions {
    by_name: HashMap<String, Vec<Run>>,
}

impl Executions {
    /// Operation: one pass over the symbols, own call in the closure.
    pub(crate) fn of(data: &LcovFileData) -> Self {
        let name_of = |symbol: &str| function_name(symbol);
        let mut by_name: HashMap<String, Vec<Run>> = HashMap::new();
        data.functions
            .iter()
            .for_each(|((symbol, line, column), hits)| {
                if let Some(name) = name_of(symbol) {
                    let run = Run {
                        line: *line,
                        column: *column,
                        hits: *hits,
                    };
                    by_name.entry(name).or_default().push(run);
                }
            });
        Self { by_name }
    }

    /// How often the function `name`, declared as `me`, ran. `rivals` are the
    /// other analysed functions of that name in the file. A run of a JSON
    /// export is this one's where it starts where its header does. Where
    /// none does (lcov gives a line only; `#[async_trait]` and attribute
    /// macros that wrap the body leave a run at the body's `{` alone), a run
    /// is this one's where its line lies in its header and in no rival's,
    /// one without a line where there is no rival. Two
    /// namesakes a report cannot tell apart get nothing: their symbols say
    /// more (`<B as T<u8>>::q`), but reading that back from the source
    /// took one function for the other in every way it was tried. `None`
    /// where no run is this function's: no measurement is invented for it.
    /// Operation: filtering, no own calls.
    pub(crate) fn of_function(
        &self,
        name: &str,
        me: &Declared,
        rivals: &[&Declared],
    ) -> Option<u64> {
        let runs = self.by_name.get(name.trim_start_matches("r#"))?;
        let at_header =
            |run: &&Run| run.line == Some(me.lines.0) && run.column == Some(me.column + 1);
        let in_header = |run: &&Run| match run.line {
            Some(line) => me.spans(line) && !rivals.iter().any(|r| r.spans(line)),
            None => rivals.is_empty(),
        };
        let exact: Vec<&Run> = runs.iter().filter(at_header).collect();
        let found = match exact.is_empty() {
            true => runs.iter().filter(in_header).collect(),
            false => exact,
        };
        (!found.is_empty()).then(|| found.iter().map(|r| r.hits).sum())
    }
}

/// How each analysed function can be placed by a report.
/// Operation: projection.
fn declared(fa: &FunctionAnalysis) -> Declared {
    Declared {
        lines: (fa.header.0, fa.line),
        column: fa.header.1,
    }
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
    let mut namesakes: HashMap<(&str, &str), Vec<Namesake>> = HashMap::new();
    for fa in all_results {
        let entry = namesakes
            .entry((fa.file.as_str(), fa.name.as_str()))
            .or_default();
        entry.push((fa.line, fa.column, as_placed(fa)));
    }
    all_results
        .iter()
        .filter_map(|fa| {
            let runs = by_file.get(&fa.file)?;
            let all = &namesakes[&(fa.file.as_str(), fa.name.as_str())];
            let me = all
                .iter()
                .find(|(line, column, _)| (*line, *column) == (fa.line, fa.column))?;
            let rivals: Vec<&Declared> = all
                .iter()
                .filter(|(line, column, _)| (*line, *column) != (fa.line, fa.column))
                .map(|(_, _, d)| d)
                .collect();
            let hits = runs.of_function(&fa.name, &me.2, &rivals)?;
            Some(((fa.file.clone(), fa.line, fa.column), hits))
        })
        .collect()
}
