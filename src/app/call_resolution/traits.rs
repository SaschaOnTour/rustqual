//! Which of a call's candidates a trait leaves: the trait's own where a path
//! names one (`<S as T>::a`), an inherent function before a trait `impl`'s
//! where it names none (`S::a`).

use super::Resolver;
use crate::app::call_targets::Target;

impl Resolver<'_> {
    /// Of `target`, the functions of the trait a path names (`<S as T>::a`):
    /// its `impl`'s for the type, or else the trait's default method. Where
    /// the workspace has neither (a foreign trait, a derive), no analysed
    /// function answers the call.
    /// Operation: filter.
    pub(super) fn of_trait(&self, target: Target, name: &str, item: &str) -> Target {
        let bare = |t: &str| t.split('<').next().unwrap_or(t).trim().to_string();
        let of_it = |i: &usize| self.traits[*i].as_deref() == Some(name);
        let defaults: Vec<usize> = self
            .of_traits
            .get(item)
            .into_iter()
            .flatten()
            .copied()
            .filter(|i| self.parents[*i].as_deref().map(bare).as_deref() == Some(name))
            .collect();
        let narrow = |found: Vec<usize>| -> Vec<usize> {
            let kept: Vec<usize> = found.iter().copied().filter(of_it).collect();
            match kept.is_empty() {
                true => defaults.clone(),
                false => kept,
            }
        };
        match target.narrowed(narrow) {
            Target::Exact(v) | Target::Imported(v) | Target::Guess(v) if v.is_empty() => {
                Target::Nothing
            }
            target => target,
        }
    }

    /// Of an exact or imported `target`, an inherent function before a trait
    /// `impl`'s of the same type in the same module, as the compiler picks
    /// (`S::a`). A guess may mean another type of that name, and keeps all.
    /// Operation: filter.
    pub(super) fn before_traits(&self, target: Target) -> Target {
        let inherent = |i: &usize| self.traits[*i].is_none();
        let narrow = |found: Vec<usize>| {
            let shadowed = |i: &usize| {
                !inherent(i)
                    && found.iter().any(|j| {
                        inherent(j)
                            && self.parents[*j] == self.parents[*i]
                            && self.same_module(*i, *j)
                    })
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
