//! How often each function of a coverage report ran, told apart from its
//! namesakes.

use std::collections::HashMap;

use super::lcov::{symbol_base_names, LcovFileData};

/// One function of a report: where it starts, the path segment before its
/// name (its type for a method, its module for a free function), and how
/// often it ran.
#[derive(Debug, Clone)]
struct Run {
    line: Option<usize>,
    owner: Option<String>,
    hits: u64,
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
        let parts = |symbol: &str| name_and_owner(symbol);
        let mut by_name: HashMap<String, Vec<Run>> = HashMap::new();
        data.function_hits.iter().for_each(|(symbol, hits)| {
            let (name, owner) = parts(symbol);
            let line = data.function_lines.get(symbol).copied();
            if let Some(name) = name {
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
    /// the type `owner` or, with `None`, a free function. Namesakes are told
    /// apart by their line, and on one line by the type in front of the
    /// name: a free function's is a module, written in lower case. What
    /// cannot be told apart counts together, which can only hide a finding.
    /// `None` where the report does not know the name.
    /// Operation: narrowing filters.
    pub(crate) fn of_function(&self, name: &str, line: usize, owner: Option<&str>) -> Option<u64> {
        let runs = self.by_name.get(name)?;
        let at_line: Vec<&Run> = runs.iter().filter(|r| r.line == Some(line)).collect();
        let candidates = match at_line.is_empty() {
            true => runs.iter().collect(),
            false => at_line,
        };
        let fits = |run: &&Run| match owner {
            Some(owner) => run.owner.as_deref() == Some(owner),
            None => !run
                .owner
                .as_deref()
                .is_some_and(|o| o.starts_with(char::is_uppercase)),
        };
        let fitting: Vec<&Run> = candidates.iter().copied().filter(fits).collect();
        let chosen = match fitting.is_empty() {
            true => candidates,
            false => fitting,
        };
        Some(chosen.iter().map(|r| r.hits).sum())
    }
}

/// The name a symbol gives its function, and the path segment before it.
/// A legacy symbol ends in a hash (`h` and 16 hex digits), which is no name.
/// Operation: slice handling.
fn name_and_owner(symbol: &str) -> (Option<String>, Option<String>) {
    let mut names = symbol_base_names(symbol);
    let is_hash = |n: &String| {
        n.len() == LEGACY_HASH_LEN + 1
            && n.starts_with('h')
            && n[1..].chars().all(|c| c.is_ascii_hexdigit())
    };
    if symbol.starts_with("_ZN") && names.last().is_some_and(is_hash) {
        names.pop();
    }
    let name = names.pop();
    (name, names.pop())
}

/// Hex digits in the hash a legacy symbol ends with.
const LEGACY_HASH_LEN: usize = 16;
