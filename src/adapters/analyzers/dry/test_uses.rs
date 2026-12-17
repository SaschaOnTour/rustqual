//! What each `#[test]` function uses, for TQ-002: the same walk that answers
//! for the whole workspace, kept apart per test.

use std::collections::{HashMap, HashSet};

use super::call_targets::CallTargetCollector;
use super::function_uses::FunctionUses;
use super::macro_input::Surroundings;
use super::split_names::{ContextRefs, SplitNames};
use crate::adapters::shared::cfg_test::has_test_attr;

/// What one test function uses.
pub(crate) struct TestUses {
    pub(crate) file: String,
    pub(crate) line: usize,
    pub(crate) name: String,
    /// Functions and methods, however sure the use is. A method's name says
    /// nothing about its receiver.
    pub(crate) functions: HashSet<String>,
    /// Types built, matched on, or named as a type or in front of `::`.
    pub(crate) types: HashSet<String>,
}

/// What the walk kept for one test; aliases are resolved at its end.
pub(super) struct TestRecord {
    uses: TestUses,
    heads: HashSet<String>,
}

/// The sets one walk fills.
#[derive(Default)]
struct Sets {
    calls: SplitNames,
    values: SplitNames,
    possible: SplitNames,
    types: HashSet<String>,
}

impl CallTargetCollector {
    /// Operation: four swaps, no own calls.
    fn swap_sets(&mut self, other: &mut Sets) {
        std::mem::swap(&mut self.names, &mut other.calls);
        std::mem::swap(&mut self.values, &mut other.values);
        std::mem::swap(&mut self.possible, &mut other.possible);
        std::mem::swap(&mut self.types, &mut other.types);
    }

    /// Walk a function with `inner`. What a test uses is also kept for itself.
    /// Integration: one of two walks.
    pub(super) fn of_one_test(&mut self, node: &syn::ItemFn, inner: impl FnOnce(&mut Self)) {
        // A test written inside a macro may not be one.
        if has_test_attr(&node.attrs) && self.surroundings == Surroundings::Code {
            self.recorded(&node.sig.ident, inner);
        } else {
            inner(self);
        }
    }

    /// Walk the test `name` into sets of its own, then add them to the rest.
    /// Operation: sets swapped around the walk, own calls in closures.
    fn recorded(&mut self, name: &syn::Ident, inner: impl FnOnce(&mut Self)) {
        let swap = |collector: &mut Self, sets: &mut Sets| collector.swap_sets(sets);
        let mut own = Sets::default();
        own.calls.in_test = self.names.in_test;
        swap(self, &mut own);
        inner(self);
        swap(self, &mut own);
        let all = |set: fn(&SplitNames) -> &ContextRefs| {
            let sets = [&own.calls, &own.values, &own.possible].into_iter();
            sets.flat_map(|names| &set(names).tests).cloned().collect()
        };
        self.tests.push(TestRecord {
            uses: TestUses {
                file: self.file.clone(),
                line: name.span().start().line,
                name: name.to_string(),
                functions: all(|names| &names.refs),
                types: own.types,
            },
            heads: all(|names| &names.heads),
        });
        self.names.absorb(own.calls);
        self.values.absorb(own.values);
        self.possible.absorb(own.possible);
    }

    /// Remember the type a path names: its last segment if `itself` (a type, or
    /// a value built or taken apart), and what stands in front of it.
    /// Operation: segment selection, no own calls.
    pub(super) fn mention_type(&mut self, path: &syn::Path, itself: bool) {
        if self.names.in_test && !self.declared.leads_to_std(path) {
            let skipped = usize::from(!itself);
            let named = path.segments.iter().rev().skip(skipped);
            let named = named.take(2 - skipped);
            self.types.extend(named.map(|s| s.ident.to_string()));
        }
    }
}

impl FunctionUses {
    /// What each test uses, with what its imports imply resolved: the original
    /// behind an alias, the enum behind an imported variant.
    /// Operation: a walk along the implications per test.
    pub(crate) fn by_test(&mut self) -> Vec<TestUses> {
        let implied = self.calls.uses.implications(&self.enums);
        let mut behind: HashMap<String, Vec<String>> = HashMap::new();
        for (name, implied) in implied.production.into_iter().chain(implied.tests) {
            behind.entry(name).or_default().push(implied);
        }
        let mut tests = std::mem::take(&mut self.tests);
        for TestRecord { uses, heads } in &mut tests {
            let mut open: Vec<&String> = heads.iter().chain(&uses.types).collect();
            let mut reached = HashSet::new();
            while let Some(name) = open.pop() {
                let next = behind.get(name).into_iter().flatten();
                open.extend(next.filter(|name| reached.insert(*name)));
            }
            uses.functions.extend(reached.into_iter().cloned());
        }
        tests.into_iter().map(|test| test.uses).collect()
    }
}
