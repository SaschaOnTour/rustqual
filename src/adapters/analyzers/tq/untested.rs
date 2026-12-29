use std::collections::{HashMap, HashSet, VecDeque};

use crate::adapters::analyzers::dry::call_kinds::declaration_key;
use crate::adapters::analyzers::dry::dead_code::DeadCodeWarning;
use crate::adapters::shared::declared_function::DeclaredFunction;

use super::{TqWarning, TqWarningKind};

/// Build the transitive closure of tested functions from seed calls and a call graph.
/// Operation: iterative BFS over call graph, no own calls.
pub(crate) fn build_transitive_tested_set(
    seed: &HashSet<String>,
    call_graph: &HashMap<String, Vec<String>>,
) -> HashSet<String> {
    let mut tested = seed.clone();
    let mut queue: VecDeque<String> = seed.iter().cloned().collect();
    while let Some(name) = queue.pop_front() {
        if let Some(callees) = call_graph.get(&name) {
            callees.iter().for_each(|callee| {
                if tested.insert(callee.clone()) {
                    queue.push_back(callee.clone());
                }
            });
        }
    }
    tested
}

/// Whether `keys` hold a use that may mean `f`: one by its bare name, or one
/// that runs what `f` is, a method or a free function (see `call_kinds`).
/// Operation: two lookups.
pub(crate) fn answers(keys: &HashSet<String>, f: &DeclaredFunction) -> bool {
    keys.contains(&f.name) || keys.contains(&declaration_key(&f.name, f.is_method))
}

/// Detect production functions that are called from prod but never from any test (TQ-003).
///
/// `in_report` are the functions the coverage run knows about at all, hits or
/// not. A finding for one of them is measurement — the report recorded that it
/// never ran; a finding for a function the report never mentions came from the
/// call graph alone, and only the finding itself can say which, since a report
/// covering some other function proves nothing here.
/// Operation: set comparison logic, no own calls.
pub(crate) fn detect_untested_functions(
    declared_fns: &[DeclaredFunction],
    prod_calls: &HashSet<String>,
    transitive_tested: &HashSet<String>,
    dead_code: &[DeadCodeWarning],
    in_report: &HashSet<String>,
) -> Vec<TqWarning> {
    // Dead code functions are already flagged — skip them for TQ-003. Where
    // the name stands says which function: a name and a line do not.
    let dead = dead_code.iter();
    let dead: HashSet<_> = dead.map(|d| (&d.file, d.line, d.column)).collect();

    declared_fns
        .iter()
        .filter(|f| {
            !f.is_test
                && !f.is_main
                && !f.dead_code_exempt
                && !f.is_api
                && !f.is_test_helper
                && !f.is_trait_impl
                && !dead.contains(&(&f.file, f.line, f.column))
                && answers(prod_calls, f)
                && !answers(transitive_tested, f)
        })
        .map(|f| TqWarning {
            file: f.file.clone(),
            line: f.line,
            column: f.column,
            function_name: f.name.clone(),
            kind: TqWarningKind::Untested {
                measured: in_report.contains(&f.name),
            },
            suppressed: false,
        })
        .collect()
}
