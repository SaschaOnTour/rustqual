//! Which of a call's candidates a trait leaves: the trait's own where a path
//! names one (`<S as T>::a`), an inherent function before a trait `impl`'s
//! where it names none (`S::a`).

use super::Resolver;
use crate::adapters::shared::path_segments;
use crate::app::call_spellings::canonical;
use crate::app::call_targets::Target;

impl Resolver<'_> {
    /// Of `target`, the functions of the trait a path names (`<S as T>::a`,
    /// `named` as the call writes the trait, through its imports): the
    /// type's `impl` of exactly that trait (`T<u8>`, `m::T`: written alike
    /// in the caller's module, or alike from `crate::`), else the one `impl`
    /// of a trait of that name (where the call finds one, the functions of
    /// its item of that trait in any module, `everywhere`, join it: an
    /// `impl` may stand in any, and the one the call means may be among
    /// them), else the trait's default method. Where several traits of that name are left
    /// (`m::T`, `n::T`), each may be the one: a guess. Where none of the
    /// candidates' traits has the name (a foreign trait, a derive, an
    /// `impl Alias for S`), no analysed function answers the call.
    /// Operation: filters, own calls in closures.
    pub(super) fn of_trait(
        &self,
        caller: usize,
        target: Target,
        everywhere: &[usize],
        named: &str,
        item: &str,
    ) -> Target {
        let name = trait_name(named);
        let trait_of = |i: &usize| self.traits[*i].as_deref();
        let same_name = |i: &usize| trait_of(i).map(trait_name) == Some(name.clone());
        // Written alike means alike only where both name it from one place.
        let from_one_place =
            |i: &usize| named.starts_with("crate::") || self.same_module(caller, *i);
        let exactly =
            |i: &usize| trait_of(i).map(canonical) == Some(canonical(named)) && from_one_place(i);
        let defaults: Vec<usize> = self
            .of_traits
            .get(item)
            .into_iter()
            .flatten()
            .copied()
            .filter(|i| self.parents[*i].as_deref().map(trait_name) == Some(name.clone()))
            .collect();
        // The functions it reaches, and whether it is one of them for sure.
        let narrow = |found: &[usize]| -> (Vec<usize>, bool) {
            let exact: Vec<usize> = found.iter().copied().filter(exactly).collect();
            let here: Vec<usize> = found.iter().copied().filter(same_name).collect();
            if !exact.is_empty() {
                (exact, true)
            } else if !here.is_empty() {
                // Those elsewhere only widen what is here, never stand alone:
                // a type of that name in another module may be another `S`.
                let mut named: Vec<usize> = here.iter().chain(everywhere).copied().collect();
                named.sort_unstable();
                named.dedup();
                named.retain(same_name);
                let sure = named.len() == 1;
                (named, sure)
            } else {
                (defaults.clone(), true)
            }
        };
        let kept = |found: Vec<usize>, kind: fn(Vec<usize>) -> Target| match narrow(&found) {
            (v, _) if v.is_empty() => Target::Nothing,
            (v, true) => kind(v),
            (v, false) => Target::Guess(v),
        };
        match target {
            Target::Exact(found) => kept(found, Target::Exact),
            Target::Imported(found) => kept(found, Target::Imported),
            Target::Guess(found) => kept(found, Target::Guess),
            Target::Nothing => Target::Nothing,
        }
    }

    /// Of an exact or imported `target`, an inherent function before a trait
    /// `impl`'s of the same type in the same module, as the compiler picks
    /// (`S::a`; `impl r#S` is `impl S`). A guess may mean another type of
    /// that name, and keeps all.
    /// Operation: filter.
    pub(super) fn before_traits(&self, target: Target) -> Target {
        let inherent = |i: &usize| self.traits[*i].is_none();
        let parent = |i: &usize| self.parents[*i].as_deref().map(canonical);
        let narrow = |found: Vec<usize>| {
            let shadowed = |i: &usize| {
                !inherent(i)
                    && found
                        .iter()
                        .any(|j| inherent(j) && parent(j) == parent(i) && self.same_module(*i, *j))
            };
            let kept: Vec<usize> = found.iter().copied().filter(|i| !shadowed(i)).collect();
            match kept.is_empty() {
                true => found,
                false => kept,
            }
        };
        match target {
            Target::Guess(_) | Target::Nothing => target,
            target => target.narrowed(narrow),
        }
    }
}

/// The name of a trait or type as written, without its path and arguments
/// (`T` of `m::T<u8>`, `r#T`).
/// Operation: path splitting.
fn trait_name(written: &str) -> String {
    let segments = path_segments::segments(written);
    let last = segments.last().copied().unwrap_or(written);
    let bare = last.split('<').next().unwrap_or(last);
    bare.trim().trim_start_matches("r#").to_string()
}
