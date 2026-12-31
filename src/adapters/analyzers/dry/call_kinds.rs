//! A method call `.q()` runs a method, a call `q()` or `module::q()` a free
//! function; `Type::q()`, a value, a name in a macro may mean either. TQ-003
//! asks which, so that a test of the one does not count for the other (#91).
//! Only the dead-code checks' sets are kept by bare name: an extra name there
//! only silences.

use std::collections::{HashMap, HashSet};

use super::use_bindings::Implications;
use crate::adapters::shared::declared_function::CallForm;

/// What the calls of a name in one context say about what it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CallKind {
    /// Only ever called on a receiver.
    Method,
    /// Only ever called by a bare or module-qualified name.
    Free,
    /// Anything else, or both.
    Either,
}

impl CallKind {
    /// Two uses of one name together.
    /// Operation: one comparison.
    fn and(self, other: CallKind) -> CallKind {
        if self == other {
            self
        } else {
            CallKind::Either
        }
    }
}

/// The kind of each name, per context.
#[derive(Clone, Debug, Default)]
pub(crate) struct ContextKinds {
    pub(crate) production: HashMap<String, CallKind>,
    pub(crate) tests: HashMap<String, CallKind>,
}

impl ContextKinds {
    /// Note one use of `name` in the given context.
    /// Operation: one merge.
    pub(crate) fn note(&mut self, in_test: bool, name: &str, kind: CallKind) {
        let map = match in_test {
            true => &mut self.tests,
            false => &mut self.production,
        };
        note_into(map, name, kind);
    }

    /// Add what another walk noted.
    /// Operation: merges, own call in the closure.
    pub(crate) fn absorb(&mut self, other: &ContextKinds) {
        let merge = |into: &mut HashMap<String, CallKind>, from: &HashMap<String, CallKind>| {
            from.iter()
                .for_each(|(name, kind)| note_into(into, name, *kind));
        };
        merge(&mut self.production, &other.production);
        merge(&mut self.tests, &other.tests);
    }

    /// What an alias is called as, its original is: after `use q as free`,
    /// `free()` is a free call of `q`, not a use that may mean either. A
    /// production rename serves tests too, a test rename only tests.
    /// Operation: one carry per context, own calls.
    pub(crate) fn carry_through(&mut self, renames: &Implications) {
        let production: Vec<&(String, String)> = renames.production.iter().collect();
        let both: Vec<&(String, String)> =
            renames.production.iter().chain(&renames.tests).collect();
        carry(&mut self.production, &production);
        carry(&mut self.tests, &both);
    }

    /// Both contexts as one.
    /// Operation: merges, own call in the closure.
    pub(crate) fn both(&self) -> HashMap<String, CallKind> {
        let mut all = self.production.clone();
        self.tests
            .iter()
            .for_each(|(name, kind)| note_into(&mut all, name, *kind));
        all
    }
}

/// Each original of `renames` (alias, original) noted with its alias's kind,
/// through chains of aliases: kinds only ever move towards `Either`, so the
/// loop ends.
/// Operation: fixpoint over the pairs, own call in the closure.
pub(crate) fn carry(map: &mut HashMap<String, CallKind>, renames: &[&(String, String)]) {
    let mut changed = true;
    while changed {
        changed = false;
        for (alias, original) in renames {
            let Some(kind) = map.get(alias).copied() else {
                continue;
            };
            let before = map.get(original).copied();
            note_into(map, original, kind);
            changed |= map.get(original).copied() != before;
        }
    }
}

/// Note one use of `name` into `map`.
/// Operation: one merge.
pub(crate) fn note_into(map: &mut HashMap<String, CallKind>, name: &str, kind: CallKind) {
    let merged = map.get(name).map_or(kind, |seen| seen.and(kind));
    map.insert(name.to_string(), merged);
}

/// The key under which the call graph and TQ-003 keep a use of `name`: the
/// name itself where the use may mean either, else a spelling no function
/// can have. A name noted nowhere may mean either.
/// Operation: one lookup.
pub(crate) fn key(name: &str, kinds: &HashMap<String, CallKind>) -> String {
    match kinds.get(name) {
        Some(CallKind::Method) => method_key(name),
        Some(CallKind::Free) => free_key(name),
        _ => name.to_string(),
    }
}

/// Every name of `names` under its key.
/// Operation: one map.
pub(crate) fn keyed<'a>(
    names: impl IntoIterator<Item = &'a String>,
    kinds: &HashMap<String, CallKind>,
) -> HashSet<String> {
    names.into_iter().map(|name| key(name, kinds)).collect()
}

/// What a method call of `name` leads to.
/// Trivial: one format.
pub(crate) fn method_key(name: &str) -> String {
    format!(".{name}")
}

/// What a free call of `name` leads to.
/// Trivial: one format.
pub(crate) fn free_key(name: &str) -> String {
    format!("{name}()")
}

/// `owners` with the keys of both kinds: what is no function, a `static` or
/// what a macro declares, is reached by a use of either kind (`*TABLE` names
/// a `static` as `q()` names a free function).
/// Operation: one extension.
pub(crate) fn answering_both(mut owners: Vec<String>) -> Vec<String> {
    let keys = |name: &String| [method_key(name), free_key(name)];
    let keyed: Vec<String> = owners.iter().flat_map(keys).collect();
    owners.extend(keyed);
    owners
}

/// What leads to the body of an item of an `impl` or a trait: its name, and
/// for a method with a receiver method calls.
/// Trivial: one list.
pub(crate) fn item_owners(name: &syn::Ident, form: CallForm) -> Vec<String> {
    let name = syn::ext::IdentExt::unraw(name).to_string();
    let keyed = declaration_key(&name, form);
    std::iter::once(name).chain(keyed).collect()
}

/// What leads to the body of the method or function `sig` declares.
/// Trivial: one call.
pub(crate) fn signature_owners(sig: &syn::Signature) -> Vec<String> {
    item_owners(&sig.ident, CallForm::of_item(sig))
}

/// The key a declaration answers to besides its name: a method with a
/// receiver to method calls, a free function to free calls; an associated
/// function without a receiver to neither, only to what names its type.
/// Trivial: one match.
pub(crate) fn declaration_key(name: &str, form: CallForm) -> Option<String> {
    match form {
        CallForm::Method => Some(method_key(name)),
        CallForm::Free => Some(free_key(name)),
        CallForm::Associated => None,
    }
}
