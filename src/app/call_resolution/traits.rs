//! Which of a call's candidates a trait leaves: those a trait may give where
//! a path names one (`<S as T>::a`), an inherent function before a trait
//! `impl`'s where it names none (`S::a`).

use super::Resolver;
use crate::adapters::shared::path_segments;
use crate::app::call_spellings::canonical;
use crate::app::call_targets::Target;

/// What a call through a trait names: its item (`a`) and the type in front
/// of it (`S` of `<S as T>::a`), if the path says.
pub(super) struct Called<'c> {
    pub(super) item: &'c str,
    pub(super) owner: Option<String>,
}

impl Resolver<'_> {
    /// Of `target`, what a call through a trait may reach (`<S as T>::a`,
    /// `named` as the call reads the trait through its imports and as it
    /// writes it): the function of the item of every `impl` of a trait of
    /// either name, as the `impl` reads or writes it, in any module
    /// (`everywhere`: an `impl` may stand in any), and the default methods of
    /// traits so named; provided one `impl` reads the trait through its
    /// imports as the call does, else what the spelling alone matches may be
    /// another trait's and the call reaches nothing. Which one it is takes the compiler's resolution, so
    /// it is a guess: narrowing it by how the trait or its arguments are
    /// written took the wrong one in every way it was tried. Where no
    /// visible `impl` of the item has such a name, the defaults are the
    /// answer only where the type has an `impl` of the trait written out
    /// without the item (`impl T for S {}`); otherwise the `impl` the call
    /// means is out of sight (a derive, a macro's `impl`, a blanket
    /// `impl<U> T for U`, `impl T for Alias`, `impl self::A`), and a default
    /// left over alone is no answer: the call reaches nothing analysed. So
    /// does a trait of `std`/`core`/`alloc`.
    /// Operation: filters, own calls in closures.
    pub(super) fn of_trait(
        &self,
        target: Target,
        everywhere: &[usize],
        (named, spelled): (&str, &str),
        call: Called<'_>,
    ) -> Target {
        let plain = named.trim_start_matches("::");
        if ["std::", "core::", "alloc::"]
            .iter()
            .any(|root| plain.starts_with(root))
        {
            return Target::Nothing;
        }
        let names = [trait_name(named), trait_name(spelled)];
        let called_so = |name: &String| names.contains(name);
        let found = match target {
            Target::Exact(found) | Target::Imported(found) | Target::Guess(found) => found,
            Target::Nothing => Vec::new(),
        };
        let candidates = found.into_iter().chain(everywhere.iter().copied());
        let (impls, certain) = self.impls_named(candidates.collect(), &names);
        let written_out = |owner: &String| {
            let pair = |name: &String| (owner.clone(), name.clone());
            names
                .iter()
                .any(|name| self.trait_impls.contains(&pair(name)))
        };
        // An `impl` the call may mean by its spelling alone is no answer
        // without one read alike: the one it means may be out of sight.
        let defaults_answer = impls.is_empty() && call.owner.as_ref().is_some_and(written_out);
        if !certain && !defaults_answer {
            return Target::Nothing;
        }
        let named_so = |i: &usize| {
            self.parents[*i]
                .as_deref()
                .map(trait_name)
                .is_some_and(|n| called_so(&n))
        };
        let defaults = self.of_traits.get(call.item).into_iter().flatten().copied();
        let mut reached: Vec<usize> = impls
            .into_iter()
            .chain(defaults.filter(|i| self.is_default(*i) && named_so(i)))
            .collect();
        reached.sort_unstable();
        reached.dedup();
        match reached.is_empty() {
            true => Target::Nothing,
            false => Target::Guess(reached),
        }
    }

    /// Of `candidates`, the functions of trait `impl`s whose trait has one of
    /// the call's `names` (through its imports, as written) as the `impl`
    /// reads or writes it, and whether one reads it through its imports as
    /// the call does (`impl Alias for S` after `use T as Alias`). An `impl`
    /// that has the name only as one side writes it may be another trait's:
    /// an import of the name may bind a value or a macro instead of the
    /// trait, or another trait (`use other::Other as T; impl T for S`).
    /// Another trait's `default` is no `<S as Default>::default`.
    /// Operation: filters.
    fn impls_named(&self, candidates: Vec<usize>, names: &[String; 2]) -> (Vec<usize>, bool) {
        let called_so = |name: &String| names.contains(name);
        let impl_names = |i: &usize| {
            self.trait_names[*i]
                .as_ref()
                .filter(|_| !self.is_default(*i))
        };
        let read_alike =
            |i: &usize| impl_names(i).is_some_and(|(imported, _)| *imported == names[0]);
        let maybe = |i: &usize| {
            impl_names(i)
                .is_some_and(|(imported, spelled)| called_so(imported) || called_so(spelled))
        };
        let certain = candidates.iter().any(read_alike);
        (candidates.into_iter().filter(maybe).collect(), certain)
    }

    /// Whether function `i` is a trait's default method: its trait is its
    /// parent (`trait r#T` as `T`).
    /// Operation: comparison.
    fn is_default(&self, i: usize) -> bool {
        let parent = self.parents[i].as_deref().map(canonical);
        parent.is_some() && self.traits[i].as_deref().map(canonical) == parent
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
pub(super) fn trait_name(written: &str) -> String {
    let segments = path_segments::segments(written);
    let last = segments.last().copied().unwrap_or(written);
    let bare = last.split('<').next().unwrap_or(last);
    bare.trim().trim_start_matches("r#").to_string()
}
