//! How often each function of a coverage report ran, told apart from its
//! namesakes.

use std::collections::{HashMap, HashSet};

use crate::adapters::analyzers::iosp::FunctionAnalysis;

use super::lcov::LcovFileData;
use super::symbols::{function_of, impl_arguments, type_arguments};
use super::type_arguments::same_argument;

/// One function of a report: where it starts, the names its symbol has in
/// front of its own, and how often it ran.
#[derive(Debug, Clone)]
struct Run {
    /// The symbol as the report writes it.
    symbol: String,
    line: Option<usize>,
    path: Vec<String>,
    /// The arguments of its `impl`'s type, in order (`impl_arguments`).
    arguments: Vec<String>,
    /// The arguments of its `impl`'s trait, in order (`impl_arguments`).
    trait_arguments: Vec<String>,
    hits: u64,
}

/// Where a function's name stands: file, line, 0-based column.
pub(crate) type Place = (String, usize, usize);

/// An analysed function, as a symbol can name it.
#[derive(Debug, Clone)]
pub(crate) struct Declared {
    /// The lines its header spans, from its first word (`pub`, `fn`) to its
    /// name: rustc records the first, the analysis names the last.
    pub(crate) lines: (usize, usize),
    /// The names rustc writes in front of its own, in order: inline modules,
    /// outer functions, the type and the trait of its `impl`.
    pub(crate) path: Vec<String>,
    /// The arguments of its `impl`'s type, in order, as written
    /// (`u8`, `u16` of `impl B<u8, u16>`), compared by `same_argument`.
    pub(crate) arguments: Vec<String>,
    /// The arguments of its `impl`'s trait, in order, as written (`u8` of
    /// `impl T<u8> for B`), compared like `arguments`.
    pub(crate) trait_arguments: Vec<String>,
}

impl Declared {
    /// How closely `run` names this function: `None` if its line is outside
    /// the header or a name of the path is missing from the symbol, in order;
    /// otherwise the number of names, then of type arguments in their
    /// places, it shares. A
    /// symbol of a bare name (`#[no_mangle]`, a hand-written report) names
    /// every function of that name alike.
    /// Operation: subsequence scan.
    fn names(&self, run: &Run) -> Option<(usize, usize)> {
        let (first, last) = self.lines;
        if run.line.is_some_and(|line| line < first || line > last) {
            return None;
        }
        if run.path.is_empty() {
            return Some((0, 0));
        }
        let mut words = run.path.iter();
        let ordered = self.path.iter().all(|name| words.any(|w| w == name));
        let pairs = self.arguments.iter().zip(&run.arguments);
        let of_trait = self.trait_arguments.iter().zip(&run.trait_arguments);
        let shared = pairs
            .chain(of_trait)
            .filter(|(own, theirs)| same_argument(own, theirs))
            .count();
        ordered.then_some((self.path.len(), shared))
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
        let parts = |symbol: &str| function_of(symbol);
        let mut by_name: HashMap<String, Vec<Run>> = HashMap::new();
        data.functions.iter().for_each(|((symbol, line), hits)| {
            if let Some((name, path)) = parts(symbol) {
                let (arguments, trait_arguments) = impl_arguments(symbol);
                let run = Run {
                    symbol: symbol.clone(),
                    line: *line,
                    path,
                    arguments,
                    trait_arguments,
                    hits: *hits,
                };
                by_name.entry(name).or_default().push(run);
            }
        });
        Self { by_name }
    }

    /// How often the function `name`, declared as `me`, ran. `rivals` are the
    /// other analysed functions of that name in the file. A run is this
    /// one's if it lies in its header and its symbol names this one's path,
    /// and no rival's path as closely: a free `q` and a method `B::q` on one
    /// line both fit `<B>::q`, which is the method's; `m::q` and `n::q` tell
    /// themselves apart; two local `q` of one body on one line do not, and
    /// neither gets a run. Where no run gives a line, every run without one
    /// is asked. `None` where no run can be this function's: no measurement
    /// is invented for it.
    /// Operation: filtering and comparison.
    pub(crate) fn of_function(
        &self,
        name: &str,
        me: &Declared,
        rivals: &[&Declared],
    ) -> Option<u64> {
        let runs = self.by_name.get(name.trim_start_matches("r#"))?;
        let (first, last) = me.lines;
        let in_header = |r: &&Run| r.line.is_some_and(|line| line >= first && line <= last);
        let mut candidates: Vec<&Run> = runs.iter().filter(in_header).collect();
        // A report merged from one with `FN` lines and one without: the runs
        // of a symbol without a line are those of the symbol with one.
        let symbols: HashSet<&str> = candidates.iter().map(|r| r.symbol.as_str()).collect();
        let lineless = |r: &&Run| r.line.is_none();
        let of_these = |r: &&Run| r.line.is_none() && symbols.contains(r.symbol.as_str());
        match candidates.is_empty() {
            true => candidates = runs.iter().filter(lineless).collect(),
            false => candidates.extend(runs.iter().filter(of_these)),
        }
        let closest = |run: &Run| rivals.iter().filter_map(|rival| rival.names(run)).max();
        let mine = |run: &&Run| {
            me.names(run)
                .is_some_and(|own| closest(run).is_none_or(|theirs| own > theirs))
        };
        let fitting: Vec<&Run> = candidates.iter().copied().filter(mine).collect();
        // Runs a rival fits exactly as closely say nothing, unless none of
        // them ran and there is one for each function they fit: then
        // neither ran. With fewer runs one of them may be no part of the
        // build (`#[cfg(not(test))]`), and which one is not known. One a
        // rival fits better is the rival's.
        let tied = |run: &&Run| me.names(run).is_some_and(|own| closest(run) == Some(own));
        let unclear: Vec<&Run> = candidates.into_iter().filter(tied).collect();
        let fits = |rival: &&&Declared| {
            unclear
                .iter()
                .any(|run| rival.names(run).is_some() && rival.names(run) == me.names(run))
        };
        let sharing = 1 + rivals.iter().filter(fits).count();
        let never = unclear.len() >= sharing && unclear.iter().all(|r| r.hits == 0);
        match (fitting.is_empty(), never) {
            (false, _) => Some(fitting.iter().map(|r| r.hits).sum()),
            (true, true) => Some(0),
            (true, false) => None,
        }
    }
}

/// How each analysed function can be named by a symbol.
/// Operation: projection.
fn declared(fa: &FunctionAnalysis) -> Declared {
    let parent = fa.parent_type.as_deref().filter(|p| !p.starts_with('<'));
    let plain = |name: &String| name.trim_start_matches("r#").to_string();
    Declared {
        lines: (fa.line.saturating_sub(fa.header_above), fa.line),
        path: fa.symbol_path.iter().map(plain).collect(),
        arguments: parent.map(type_arguments).unwrap_or_default(),
        trait_arguments: fa
            .trait_path
            .as_deref()
            .map(type_arguments)
            .unwrap_or_default(),
    }
}

/// A function of one name in one file: its line, column and what it is.
type Namesake = (usize, usize, Declared);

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
    let as_named = |fa: &FunctionAnalysis| declared(fa);
    let mut namesakes: HashMap<(&str, &str), Vec<Namesake>> = HashMap::new();
    for fa in all_results {
        let entry = namesakes
            .entry((fa.file.as_str(), fa.name.as_str()))
            .or_default();
        entry.push((fa.line, fa.column, as_named(fa)));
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
