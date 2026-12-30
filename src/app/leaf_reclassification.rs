//! Leaf reclassification: a violation whose own calls all target safe
//! functions is an operation. A call that sees a function declared in a body
//! is resolved by where it stands (`FunctionAnalysis.local_calls`); every
//! other call as `call_resolution` resolves it: through its imports, in the
//! module its path names.

use crate::adapters::analyzers::iosp::{Classification, FunctionAnalysis};
use crate::app::call_resolution::Resolver;
use crate::app::call_targets::CallTargets;
use crate::app::call_targets::Target;

/// What a call can be excused by, in one round of leaf reclassification.
struct Excuses {
    /// Whether each function is safe, by its index.
    safe: Vec<bool>,
}

impl Excuses {
    /// Collect what is safe in one round.
    /// Operation: one pass over the results.
    fn of(results: &[FunctionAnalysis]) -> Self {
        let violates =
            |f: &FunctionAnalysis| matches!(f.classification, Classification::Violation { .. });
        Self {
            safe: results.iter().map(|f| !violates(f)).collect(),
        }
    }

    /// Whether the functions at `places` in `caller`'s file are all safe.
    /// Operation: lookups.
    fn all_placed_safe(
        &self,
        resolver: &Resolver<'_>,
        caller: &FunctionAnalysis,
        places: &[(usize, usize)],
    ) -> bool {
        let safe = |place: &(usize, usize)| {
            resolver
                .placed(&caller.file, *place)
                .is_some_and(|i| self.safe[i])
        };
        places.iter().all(safe)
    }

    /// Whether `target`, the call `call` of `caller`, reaches a safe
    /// function: all a module it names declares (of one `impl` type), any a
    /// module of that name in its crate declares, for a guess any. A call
    /// that reaches nothing analysed is excused unless it may reach a local
    /// function.
    /// Operation: match + lookups.
    fn excuse(
        &self,
        resolver: &Resolver<'_>,
        caller: &FunctionAnalysis,
        call: &str,
        target: Option<&Target>,
    ) -> bool {
        let safe = |i: &usize| self.safe[*i];
        let local: Vec<_> = caller
            .local_calls
            .iter()
            .filter(|l| !l.only && l.name == call)
            .collect();
        let seen = |place: &(usize, usize)| self.all_placed_safe(resolver, caller, &[*place]);
        let seen_safe = local.iter().any(|l| l.places.iter().any(seen));
        // Of one `impl`'s type all must be safe (`cfg` twins: each build
        // has one); of several (`G<u8>`, `G<u16>`, whose arguments a call
        // loses) the call reaches one.
        let all_of_a_type = |found: &[usize]| {
            found.iter().any(|i| {
                let parent = resolver.parent(*i);
                found
                    .iter()
                    .filter(|j| resolver.parent(**j) == parent)
                    .all(safe)
            })
        };
        seen_safe
            || match target {
                None | Some(Target::Nothing | Target::Through) => local.is_empty(),
                Some(Target::Exact(found)) => all_of_a_type(found),
                Some(Target::Imported(found) | Target::Guess(found)) => found.iter().any(safe),
            }
    }

    /// Whether every call of `caller` targets a safe function.
    /// Operation: two scans, own calls in closures.
    fn excuses_all(&self, calls: &CallTargets<'_>, i: usize, caller: &FunctionAnalysis) -> bool {
        let resolver = &calls.resolver;
        let mut resolved = caller.local_calls.iter().filter(|l| l.only);
        resolved.all(|l| self.all_placed_safe(resolver, caller, &l.places))
            && caller.own_calls.iter().all(|call| {
                // Each path a name is written as is a call of its own.
                match calls.targets(i, call) {
                    [] => self.excuse(resolver, caller, call, None),
                    targets => targets
                        .iter()
                        .all(|t| self.excuse(resolver, caller, call, Some(t))),
                }
            })
    }
}

/// Reclassify Violations whose own calls all target safe functions.
/// Safe = any non-Violation (Operations, Trivials, and Integrations). A
/// call that sees a function declared in a body is excused by that function
/// alone, every other one as the resolver resolves it (`Excuses::excuse`).
/// Iterates until stable to handle cascading reclassification.
/// Operation: loop + set operations, own calls in closures.
pub(crate) fn apply_leaf_reclassification(
    results: &mut [FunctionAnalysis],
    calls: &CallTargets<'_>,
) {
    let collect = Excuses::of;
    loop {
        let excuses = collect(results);
        let mut changed = false;
        results.iter_mut().enumerate().for_each(|(i, fa)| {
            if matches!(fa.classification, Classification::Violation { .. })
                && excuses.excuses_all(calls, i, fa)
            {
                // Its calls stay: excused is not gone, and the module
                // cohesion check follows them.
                fa.classification = Classification::Operation;
                fa.severity = None;
                fa.effort_score = None;
                changed = true;
            }
        });

        if !changed {
            break;
        }
    }
}
