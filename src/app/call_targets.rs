//! The targets of every own call, resolved once (`call_resolution`) and read
//! by `qual:recursive`, leaf reclassification and the `dot` call graph.

use crate::adapters::analyzers::iosp::trait_impls::TraitImpls;
use crate::adapters::analyzers::iosp::FunctionAnalysis;
use crate::adapters::shared::reachability::ModulePlaces;
use crate::app::call_resolution::Resolver;
use crate::domain::FunctionPlace;

/// What an own call reaches, functions given by their index in the results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    /// Nothing analysed: an `extern` function, a re-export of `std`, a
    /// name no analysed function has (what a macro writes, a parameter).
    Nothing,
    /// What the module its path names declares under the item's name.
    Exact(Vec<usize>),
    /// What a module of that name in the caller's crate declares: a module a
    /// `use` the path does not show brings in.
    Imported(Vec<usize>),
    /// Every function of the item's name: a method call, whose receiver's
    /// type is not known, or a path through a re-export.
    Guess(Vec<usize>),
}

impl Target {
    /// The same kind of target, its functions put through `narrow`.
    /// Operation: match.
    pub(crate) fn narrowed(self, narrow: impl Fn(Vec<usize>) -> Vec<usize>) -> Self {
        match self {
            Self::Exact(found) => Self::Exact(narrow(found)),
            Self::Imported(found) => Self::Imported(narrow(found)),
            Self::Guess(found) => Self::Guess(narrow(found)),
            Self::Nothing => Self::Nothing,
        }
    }

    /// The functions it certainly reaches: all of an exact or imported
    /// target, a guess only where one function has that name.
    /// Operation: match.
    pub(crate) fn certain(&self) -> &[usize] {
        match self {
            Self::Exact(found) | Self::Imported(found) => found,
            Self::Guess(found) if found.len() == 1 => found,
            Self::Guess(_) | Self::Nothing => &[],
        }
    }
}

/// What each call of each function reaches, by the function's index.
pub(crate) struct CallTargets<'m> {
    pub(crate) resolver: Resolver<'m>,
    targets: Vec<Vec<(String, Vec<Target>)>>,
}

impl<'m> CallTargets<'m> {
    /// Resolve every own call of `results`.
    /// Operation: map over the results, own calls in closures.
    pub(crate) fn of(
        results: &[FunctionAnalysis],
        modules: &'m ModulePlaces,
        trait_impls: TraitImpls,
    ) -> Self {
        let resolver = Resolver::of(results, modules, trait_impls);
        let resolve = |(i, f): (usize, &FunctionAnalysis)| {
            let each = |call: &String| (call.clone(), resolver.resolve(i, f, call));
            f.own_calls.iter().map(each).collect()
        };
        let targets = results.iter().enumerate().map(resolve).collect();
        Self { resolver, targets }
    }

    /// What the calls `call` of function `i` stands for reach, one target
    /// per path they are written as; empty for a call it was not resolved
    /// for.
    /// Operation: lookup.
    pub(crate) fn targets(&self, i: usize, call: &str) -> &[Target] {
        let calls = self.targets.get(i).into_iter().flatten();
        let found = calls.into_iter().find(|(c, _)| c == call);
        found.map_or(&[], |(_, t)| t.as_slice())
    }

    /// Take the targets at `paths` (places among those `targets` gives) out
    /// of the call `call` of function `i`: the paths a recursion writes,
    /// which `qual:recursive` removes while the call's other paths stay.
    /// Operation: filter in place.
    pub(crate) fn drop_paths(&mut self, i: usize, call: &str, paths: &[usize]) {
        let calls = self.targets.get_mut(i).into_iter().flatten();
        if let Some((_, targets)) = calls.into_iter().find(|(c, _)| c == call) {
            let mut at = 0;
            targets.retain(|_| {
                at += 1;
                !paths.contains(&(at - 1))
            });
        }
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
/// An exact or imported target is drawn as it is, for a method call or
/// `Self::f` narrowed to the caller's own impl first, then its type; of a
/// guess, those of the caller's own impl, then its type, in the caller's
/// module first, then anywhere, and of those the ones in the caller's file.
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
    type Near<'a> = &'a dyn Fn(usize) -> bool;
    let among = |found: &[usize], near: Near<'_>| -> Vec<usize> {
        found.iter().copied().filter(|&j| near(j)).collect()
    };
    let first_of = |found: &[usize], tiers: &[Near<'_>]| {
        let mut nearest = tiers.iter().map(|near| among(found, *near));
        nearest
            .find(|t| !t.is_empty())
            .unwrap_or_else(|| found.to_vec())
    };
    let spelled = caller.own_calls.iter().flat_map(|call| {
        let own_kind = call.starts_with('.') || call.starts_with("Self::");
        let impl_of = |j: usize| own_kind && results[j].parent_type == caller.parent_type;
        let type_of = |j: usize| {
            let parent = results[j].parent_type.as_deref().map(bare);
            own_kind && own_type.is_some() && parent == own_type
        };
        let here = |j: usize| calls.resolver.same_module(i, j);
        let impl_here = |j: usize| impl_of(j) && here(j);
        let type_here = |j: usize| type_of(j) && here(j);
        let same_file = |j: usize| results[j].file == caller.file;
        let each = move |target: &Target| match target {
            Target::Exact(found) | Target::Imported(found) => {
                first_of(found, &[&impl_of, &type_of])
            }
            // Of a guess, the nearest: in the caller's module first, of
            // those the caller's own impl's, then its type's; then the
            // caller's file's.
            Target::Guess(found) => {
                let tiers: &[Near<'_>] = &[&impl_here, &type_here, &here, &impl_of, &type_of];
                let near = first_of(found, tiers);
                first_of(&near, &[&same_file])
            }
            Target::Nothing => Vec::new(),
        };
        calls
            .targets(i, call)
            .iter()
            .flat_map(each)
            .collect::<Vec<_>>()
    });
    local.chain(spelled).collect()
}
