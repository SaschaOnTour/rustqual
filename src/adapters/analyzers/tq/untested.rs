use std::collections::{HashMap, HashSet, VecDeque};

use crate::adapters::analyzers::dry::call_kinds::declaration_key;
use crate::adapters::analyzers::dry::dead_code::DeadCodeWarning;
use crate::adapters::shared::declared_function::DeclaredFunction;

use super::executions::Place;
use super::{TqWarning, TqWarningKind};

/// Build the transitive closure of tested functions from seed calls and a call graph.
/// Integration: the seed, and what it reaches.
pub(crate) fn build_transitive_tested_set(
    seed: &HashSet<String>,
    call_graph: &HashMap<String, Vec<String>>,
) -> HashSet<String> {
    let mut tested = reached_beyond(seed, call_graph);
    tested.extend(seed.iter().cloned());
    tested
}

/// What `roots` reach through the call graph, the roots themselves only
/// where something reaches them: a function a coverage run executed is
/// tested by its place, and its name, which a namesake may have, is no
/// evidence for that namesake.
/// Operation: iterative BFS over call graph, no own calls.
pub(crate) fn reached_beyond(
    roots: &HashSet<String>,
    call_graph: &HashMap<String, Vec<String>>,
) -> HashSet<String> {
    let mut reached = HashSet::new();
    let mut queue: VecDeque<&String> = roots.iter().collect();
    while let Some(name) = queue.pop_front() {
        if let Some(callees) = call_graph.get(name) {
            callees.iter().for_each(|callee| {
                if reached.insert(callee.clone()) {
                    queue.push_back(callee);
                }
            });
        }
    }
    reached
}

/// Whether `keys` hold a use that may mean `f`: one by its bare name, or one
/// that runs what `f` is, a method or a free function (see `call_kinds`); for
/// a function a block declares, also one by its own key.
/// Operation: lookups per name.
pub(crate) fn answers(keys: &HashSet<String>, f: &DeclaredFunction) -> bool {
    let by = |name: &String| {
        keys.contains(name)
            || declaration_key(name, f.call_form).is_some_and(|key| keys.contains(&key))
    };
    by(&f.name) || f.scope_key.as_ref().is_some_and(by)
}

/// Whether a function is none TQ-003 asks for a test: a test itself, one the
/// test harness runs in some build, an entry point, or one excused as dead
/// code, API, test helper or trait method.
/// Operation: flag checks.
fn is_excused(f: &DeclaredFunction) -> bool {
    f.is_test
        || f.runs_as_test
        || f.is_main
        || f.dead_code_exempt
        || f.is_api
        || f.is_test_helper
        || f.is_trait_impl
}

/// Detect production functions that are called from prod but never from any test (TQ-003).
///
/// `runs` say how often each function the coverage run measured ran, by
/// where its name stands. One that ran is tested. A finding for one that
/// did not is measurement — the report recorded that it never ran; a
/// finding for a function the report has no run of came from the call graph
/// alone, and only the finding itself can say which, since a report
/// covering some other function proves nothing here.
/// Operation: set comparison logic, no own calls.
pub(crate) fn detect_untested_functions(
    declared_fns: &[DeclaredFunction],
    prod_calls: &HashSet<String>,
    transitive_tested: &HashSet<String>,
    dead_code: &[DeadCodeWarning],
    runs: &HashMap<Place, u64>,
) -> Vec<TqWarning> {
    let runs_of = |f: &DeclaredFunction| runs.get(&(f.file.clone(), f.line, f.column)).copied();
    // Dead code functions are already flagged — skip them for TQ-003. Where
    // the name stands says which function: a name and a line do not.
    let dead = dead_code.iter();
    let dead: HashSet<_> = dead.map(|d| (&d.file, d.line, d.column)).collect();

    declared_fns
        .iter()
        .filter(|f| {
            !is_excused(f)
                && !dead.contains(&(&f.file, f.line, f.column))
                && answers(prod_calls, f)
                && !answers(transitive_tested, f)
                && !runs_of(f).is_some_and(|hits| hits > 0)
        })
        .map(|f| TqWarning {
            file: f.file.clone(),
            line: f.line,
            column: f.column,
            function_name: f.name.clone(),
            kind: TqWarningKind::Untested {
                measured: runs_of(f).is_some(),
            },
            suppressed: false,
        })
        .collect()
}
