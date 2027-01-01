//! Where a `use` holds: a rename of a file, a module or a block means its
//! original in all of it, and the walk reads it so there (`Locals`).

use super::call_targets::CallTargetCollector;
use super::macro_input::Surroundings;
use crate::adapters::shared::use_tree;

impl CallTargetCollector {
    /// Walk a file or a module with `inner`: it sees nothing of the body
    /// around it but its own functions, and the renames of its `use`s.
    /// Integration: locals swapped around the walk.
    pub(super) fn in_module(&mut self, items: &[syn::Item], inner: impl FnOnce(&mut Self)) {
        let own = self.locals.of_module(items);
        let outer = std::mem::replace(&mut self.locals, own);
        inner(self);
        self.locals = outer;
    }

    /// Keep what a `use` implies. A rename of a block, or of a module in a
    /// body, means its original there alone: the walk resolves it where it
    /// stands, and it joins the renames only as `block_renames`, for the
    /// readers an extra name only silences.
    /// Operation: leaf split, no own calls but the recording.
    pub(super) fn record_use_item(&mut self, node: &syn::ItemUse) {
        let mut leaves = use_tree::leaves(&node.tree);
        if self.in_body && self.surroundings == Surroundings::Code {
            let renames = use_tree::UseLeaves {
                renames: std::mem::take(&mut leaves.renames),
                ..Default::default()
            };
            self.names.block_renames.record(self.names.in_test, renames);
        }
        self.names.record_use(leaves);
    }
}
