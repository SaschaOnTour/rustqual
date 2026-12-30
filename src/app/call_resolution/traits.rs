//! Which of a call's candidates the compiler picks where a type has an
//! inherent function and a trait `impl`'s of one name: the inherent one
//! (`S::a`).

use super::Resolver;
use crate::app::call_spellings::canonical;
use crate::app::call_targets::Target;

impl Resolver<'_> {
    /// Of an exact or imported `target`, an inherent function before a trait
    /// `impl`'s of the same type in the same module, as the compiler picks
    /// (`S::a`; `impl r#S` is `impl S`). A guess may mean another type of
    /// that name, and keeps all.
    /// Operation: filter.
    pub(super) fn before_traits(&self, target: Target) -> Target {
        let inherent = |i: &usize| !self.in_traits[*i];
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
            Target::Guess(_) | Target::Nothing | Target::Through => target,
            target => target.narrowed(narrow),
        }
    }
}
