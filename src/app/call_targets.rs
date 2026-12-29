//! The targets of every own call, resolved once (`call_resolution`) and read
//! by `qual:recursive`, leaf reclassification and the `dot` call graph.

use crate::adapters::analyzers::iosp::FunctionAnalysis;
use crate::adapters::shared::reachability::ModulePlaces;
use crate::app::call_resolution::{Resolver, Target};
use crate::domain::FunctionPlace;

/// What each call of each function reaches, by the function's index.
pub(crate) struct CallTargets<'m> {
    pub(crate) resolver: Resolver<'m>,
    targets: Vec<Vec<(String, Target)>>,
}

impl<'m> CallTargets<'m> {
    /// Resolve every own call of `results`.
    /// Operation: map over the results, own calls in closures.
    pub(crate) fn of(results: &[FunctionAnalysis], modules: &'m ModulePlaces) -> Self {
        let resolver = Resolver::of(results, modules);
        let resolve = |(i, f): (usize, &FunctionAnalysis)| {
            let each = |call: &String| (call.clone(), resolver.resolve(i, f, call));
            f.own_calls.iter().map(each).collect()
        };
        let targets = results.iter().enumerate().map(resolve).collect();
        Self { resolver, targets }
    }

    /// What the call `call` of function `i` reaches; `None` for a call it
    /// was not resolved for.
    /// Operation: lookup.
    pub(crate) fn target(&self, i: usize, call: &str) -> Option<&Target> {
        let calls = self.targets.get(i).into_iter().flatten();
        calls.into_iter().find(|(c, _)| c == call).map(|(_, t)| t)
    }
}

/// Record on each function the functions its calls reach, by place, for the
/// `dot` graph: a call that sees a function declared in a body reaches that
/// one; every other one what it resolves to (`drawn`).
/// Operation: one pass over the results, own calls in closures.
pub(crate) fn record_callees(results: &mut [FunctionAnalysis], calls: &CallTargets<'_>) {
    let drawn_of = |i: usize, results: &[FunctionAnalysis]| drawn(results, calls, i);
    let callees: Vec<Vec<usize>> = (0..results.len()).map(|i| drawn_of(i, results)).collect();
    let place = |j: &usize| {
        let f = &results[*j];
        FunctionPlace {
            file: f.file.clone(),
            line: f.line,
            column: f.column,
        }
    };
    let places: Vec<Vec<FunctionPlace>> = callees
        .iter()
        .map(|c| c.iter().map(place).collect())
        .collect();
    results
        .iter_mut()
        .zip(places)
        .for_each(|(f, places)| f.callees = places);
}

/// The functions the calls of `results[i]` reach, as the graph draws them.
/// A target the call resolves to with certainty is drawn as it is; of a
/// method call, or `Self::f`, the caller's own impl first, then its type;
/// of a guess, those in the caller's file first.
/// Operation: filters per call, own calls in closures.
fn drawn(results: &[FunctionAnalysis], calls: &CallTargets<'_>, i: usize) -> Vec<usize> {
    let caller = &results[i];
    let at = |place: &(usize, usize)| calls.resolver.placed(&caller.file, *place);
    let local = caller
        .local_calls
        .iter()
        .flat_map(|l| l.places.iter().filter_map(at));
    let bare = |t: &str| t.split('<').next().unwrap_or(t).trim().to_string();
    let own_type = caller.parent_type.as_deref().map(bare);
    type Near<'a> = &'a dyn Fn(&FunctionAnalysis) -> bool;
    let among = |found: &[usize], near: Near<'_>| -> Vec<usize> {
        found
            .iter()
            .copied()
            .filter(|&j| near(&results[j]))
            .collect()
    };
    let first_of = |found: &[usize], tiers: &[Near<'_>]| {
        let mut nearest = tiers.iter().map(|near| among(found, *near));
        nearest
            .find(|t| !t.is_empty())
            .unwrap_or_else(|| found.to_vec())
    };
    let spelled = caller.own_calls.iter().flat_map(|call| {
        let own_kind = call.starts_with('.') || call.starts_with("Self::");
        let impl_of = |f: &FunctionAnalysis| own_kind && f.parent_type == caller.parent_type;
        let type_of = |f: &FunctionAnalysis| {
            own_kind && own_type.is_some() && f.parent_type.as_deref().map(bare) == own_type
        };
        let same_file = |f: &FunctionAnalysis| f.file == caller.file;
        match calls.target(i, call) {
            Some(Target::Exact(found) | Target::Imported(found)) => {
                first_of(found, &[&impl_of, &type_of])
            }
            // Of a guess, the nearest, and of those the caller's file's.
            Some(Target::Guess(found)) => {
                let near = first_of(found, &[&impl_of, &type_of]);
                first_of(&near, &[&same_file])
            }
            Some(Target::Nothing) | None => Vec::new(),
        }
    });
    local.chain(spelled).collect()
}
