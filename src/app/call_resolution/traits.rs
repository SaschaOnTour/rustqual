//! Which of a call's candidates a trait leaves: those a trait may give where
//! a path names one (`<S as T>::a`), an inherent function before a trait
//! `impl`'s where it names none (`S::a`).

use super::Resolver;
use crate::adapters::shared::path_segments;
use crate::app::call_spellings::canonical;
use crate::app::call_targets::Target;

impl Resolver<'_> {
    /// Of `target`, what a call through a trait may reach (`<S as T>::a`,
    /// `named` as the call writes the trait, through its imports): the
    /// function of the item of every `impl` of a trait of that name, in any
    /// module (`everywhere`: an `impl` may stand in any), and the default
    /// methods of traits of that name. Which one it is takes the compiler's
    /// resolution, so it is a guess: narrowing it by how the trait or its
    /// arguments are written took the wrong one in every way it was tried.
    /// A trait of `std`/`core`/`alloc`, or one no `impl` and no trait of the
    /// workspace has (a derive, a foreign trait), reaches nothing analysed.
    /// Operation: filters, own calls in closures.
    pub(super) fn of_trait(
        &self,
        target: Target,
        everywhere: &[usize],
        named: &str,
        item: &str,
    ) -> Target {
        let plain = named.trim_start_matches("::");
        if ["std::", "core::", "alloc::"]
            .iter()
            .any(|root| plain.starts_with(root))
        {
            return Target::Nothing;
        }
        let name = trait_name(named);
        // A default method: its trait is its parent (`trait r#T` as `T`).
        let default_of = |i: &usize| {
            let parent = self.parents[*i].as_deref().map(canonical);
            parent.is_some() && self.traits[*i].as_deref().map(canonical) == parent
        };
        // An `impl` of a trait of that name, as the `impl` and the call read
        // it through their imports (`impl Alias for S` after `use T as
        // Alias`): another trait's `default` is no `<S as Default>::default`.
        let of_an_impl = |i: &usize| {
            let trait_named = self.traits[*i].as_deref().map(trait_name);
            trait_named == Some(name.clone()) && !default_of(i)
        };
        let defaults = self.of_traits.get(item).into_iter().flatten().copied();
        let named_so =
            |i: &usize| self.parents[*i].as_deref().map(trait_name) == Some(name.clone());
        let found = match target {
            Target::Exact(found) | Target::Imported(found) | Target::Guess(found) => found,
            Target::Nothing => Vec::new(),
        };
        let mut reached: Vec<usize> = found
            .into_iter()
            .chain(everywhere.iter().copied())
            .filter(of_an_impl)
            .chain(defaults.filter(|i| default_of(i) && named_so(i)))
            .collect();
        reached.sort_unstable();
        reached.dedup();
        match reached.is_empty() {
            true => Target::Nothing,
            false => Target::Guess(reached),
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
