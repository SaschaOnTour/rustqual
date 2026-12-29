//! A `macro_rules!` body is used where the macro is invoked: its uses are
//! put aside while the walk runs and added once it is known whether
//! production invokes the macro.

use super::body_uses::{invocation_of, BodyRecord, Sets};
use super::call_kinds::answering_both;
use super::call_targets::CallTargetCollector;
use super::implicit_uses::input_of;
use super::macro_input::{definition_pieces, Surroundings};
use crate::adapters::shared::macro_declarations::declared_names;
use crate::adapters::shared::macro_tokens;

/// A `macro_rules!` definition. What its body uses is used where the macro is
/// invoked, which is known only after the walk.
pub(super) struct Definition {
    /// `name!`, as an invocation is recorded — see `invocation_of` — and the
    /// same for every alias.
    pub(super) invoked_as: Vec<String>,
    /// `#[macro_export]`: code outside the workspace may invoke it.
    pub(super) exported: bool,
    pub(super) sets: Sets,
}

impl CallTargetCollector {
    /// Walk the definition of the macro `name` into sets of its own. For the
    /// graph, invoking it leads to what its body uses. Where that does not read
    /// as Rust, it leads to every name there is: one too many only silences.
    /// An item it declares also leads to whatever any invocation is given.
    /// Operation: the recorded walk, own calls in closures.
    pub(super) fn of_one_definition(
        &mut self,
        node: &syn::ItemMacro,
        name: &syn::Ident,
        inner: impl FnOnce(&mut Self),
    ) {
        let walk = |v: &mut Self| v.in_own_sets(inner);
        let sets = walk(self);
        let aliases = self.own_macros.aliases.get(&name.to_string());
        let aliases = aliases.into_iter().flatten().cloned();
        let names: Vec<String> = aliases.chain([name.to_string()]).collect();
        let nodes = |node: fn(&String) -> String| names.iter().map(node).collect::<Vec<_>>();
        let invoked_as = nodes(|name| invocation_of(name));
        let inputs = nodes(|name| input_of(name));
        let unread = || macro_tokens::all_idents(&definition_pieces(&node.mac.tokens).1);
        let record = |sets: &Sets| {
            let mut body = sets.record(invoked_as.clone(), None);
            body.leads.extend(unread());
            body
        };
        self.bodies.push(record(&sets));
        let leads = inputs.into_iter().chain([invocation_of(name)]).collect();
        let owners = answering_both(declared_names(&node.mac.tokens));
        self.bodies.push(BodyRecord::leading(owners, leads));
        // Whoever invokes the macro that writes this one may invoke this one.
        if self.surroundings == Surroundings::MacroSyntax {
            self.leads.insert(invocation_of(name));
        }
        self.definitions.push(Definition {
            invoked_as,
            exported: node.attrs.iter().any(|a| a.path().is_ident("macro_export")),
            sets,
        });
    }

    /// Add what the macro bodies use: as it stands for a macro production
    /// invokes, directly or through another one; as possible uses for the rest,
    /// which may still be invoked where the walk cannot see it.
    /// Operation: fixpoint over the definitions, own calls in closures.
    pub(super) fn settle_definitions(&mut self) {
        let mut open = std::mem::take(&mut self.definitions);
        let absorb = |v: &mut Self, sets: Sets| v.absorb_sets(sets);
        loop {
            let invoked = &self.names.refs.production;
            let runs = |d: &Definition| {
                d.exported || d.invoked_as.iter().any(|name| invoked.contains(name))
            };
            let (run, rest): (Vec<_>, Vec<_>) = open.into_iter().partition(runs);
            open = rest;
            if run.is_empty() {
                break;
            }
            run.into_iter().for_each(|d| absorb(self, d.sets));
        }
        for mut definition in open {
            // What a `use` in the body binds is no use of anything yet.
            let uses = std::mem::take(&mut definition.sets.calls.uses);
            self.names.uses.production.extend(uses.production);
            self.names.uses.tests.extend(uses.tests);
            // No `values`: inside a macro a mere name is a possible use already.
            self.possible.absorb(definition.sets.calls);
            self.possible.absorb(definition.sets.possible);
        }
    }
}
