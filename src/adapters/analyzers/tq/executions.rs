//! How often each function of a coverage report ran, told apart from its
//! namesakes.

use std::collections::HashMap;

use crate::adapters::analyzers::iosp::FunctionAnalysis;

use super::lcov::LcovFileData;
use super::symbols::function_of;

/// One function of a report: where it starts, the path segment before its
/// name (its type for a method, its module for a free function), and how
/// often it ran.
#[derive(Debug, Clone)]
struct Run {
    line: Option<usize>,
    owner: Option<String>,
    hits: u64,
}

/// Where a function's name stands: file, line, 0-based column.
pub(crate) type Place = (String, usize, usize);

/// An analysed function of some name in a file: line, column and owner.
type Namesake = (usize, usize, Option<String>);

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
        let parts = |symbol: &str| function_of(symbol);
        let mut by_name: HashMap<String, Vec<Run>> = HashMap::new();
        data.function_hits.iter().for_each(|(symbol, hits)| {
            let line = data.function_lines.get(symbol).copied();
            if let Some((name, owner)) = parts(symbol) {
                let run = Run {
                    line,
                    owner,
                    hits: *hits,
                };
                by_name.entry(name).or_default().push(run);
            }
        });
        Self { by_name }
    }

    /// How often the function `name` that starts at `line` ran, a method of
    /// the type `owner` or, with `None`, a free function. `rivals` are the
    /// other analysed functions of that name in the file: their line and
    /// owner. A run recorded at another line is another function's. Of the
    /// rest, a run is this one's if its owner is this one's or it has none,
    /// and otherwise if no rival can claim it: a method rival claims the runs
    /// of its type, a free rival every run no method claims. So a trait's
    /// default method (recorded for the implementing type) or a free
    /// function of a crate named in capitals keeps its runs. `None` where no
    /// run can be this function's: no measurement is invented for it.
    /// Operation: narrowing filters.
    pub(crate) fn of_function(
        &self,
        name: &str,
        line: usize,
        owner: Option<&str>,
        rivals: &[(usize, Option<&str>)],
    ) -> Option<u64> {
        let runs = self.by_name.get(name)?;
        let at_line: Vec<&Run> = runs.iter().filter(|r| r.line == Some(line)).collect();
        let (candidates, rivals): (Vec<&Run>, Vec<Option<&str>>) = match at_line.is_empty() {
            true => (
                runs.iter().filter(|r| r.line.is_none()).collect(),
                rivals.iter().map(|r| r.1).collect(),
            ),
            false => (
                at_line,
                rivals.iter().filter(|r| r.0 == line).map(|r| r.1).collect(),
            ),
        };
        let claimed = |theirs: &str| rivals.contains(&Some(theirs));
        let free_rival = rivals.contains(&None);
        let fits = |run: &&&Run| match (owner, run.owner.as_deref()) {
            (_, None) => true,
            (Some(owner), Some(theirs)) => theirs == owner || !(claimed(theirs) || free_rival),
            (None, Some(theirs)) => !claimed(theirs),
        };
        let fitting: Vec<&&Run> = candidates.iter().filter(fits).collect();
        (!fitting.is_empty()).then(|| fitting.iter().map(|r| r.hits).sum())
    }
}

/// How often each analysed function ran, by where its name stands, for the
/// functions the report has a run of. TQ-003, TQ-004 and TQ-005 all read
/// this, so they cannot disagree about which function a symbol is.
/// Operation: one lookup per function, own calls in closures.
pub(crate) fn runs_by_place(
    all_results: &[FunctionAnalysis],
    report: &HashMap<String, LcovFileData>,
) -> HashMap<Place, u64> {
    let of = |data: &LcovFileData| Executions::of(data);
    let by_file: HashMap<&String, Executions> =
        report.iter().map(|(file, data)| (file, of(data))).collect();
    let owner = |fa: &FunctionAnalysis| {
        fa.parent_type
            .as_deref()
            .map(|t| t.split('<').next().unwrap_or(t).to_string())
    };
    let mut namesakes: HashMap<(&str, &str), Vec<Namesake>> = HashMap::new();
    for fa in all_results {
        let entry = namesakes
            .entry((fa.file.as_str(), fa.name.as_str()))
            .or_default();
        entry.push((fa.line, fa.column, owner(fa)));
    }
    all_results
        .iter()
        .filter_map(|fa| {
            let runs = by_file.get(&fa.file)?;
            let others = &namesakes[&(fa.file.as_str(), fa.name.as_str())];
            let rivals: Vec<(usize, Option<&str>)> = others
                .iter()
                .filter(|(line, column, _)| (*line, *column) != (fa.line, fa.column))
                .map(|(line, _, owner)| (*line, owner.as_deref()))
                .collect();
            let hits = runs.of_function(&fa.name, fa.line, owner(fa).as_deref(), &rivals)?;
            Some(((fa.file.clone(), fa.line, fa.column), hits))
        })
        .collect()
}
