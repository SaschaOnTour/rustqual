//! The renames of the `use`s of blocks and of modules: there, the alias is
//! the original, resolved where it stands rather than pooled by bare name.

use super::{Locals, Named};
use crate::adapters::shared::use_tree;

/// How many renames a chain follows: `use a as b; use b as c;` is two.
const MOST_RENAMES: usize = 8;

impl Locals {
    /// Bind `alias`, which a `use` of a block or a module in a body gives
    /// to what `original` names: there, the alias is the original.
    /// Operation: push and index, no own calls.
    fn bind_rename(&mut self, alias: String, original: Rename, test_only: bool) {
        self.bind_at(alias, test_only, Named::Function, None);
        if let Some(bound) = self.bound.last_mut() {
            bound.original = Some(original);
        }
    }

    /// What `name` may mean here, through the renames of the blocks and
    /// modules around it (`use crate::work as first; use first as second;`):
    /// the nearest binding decides, and a chain ends after a few steps. The
    /// original alone where every rename on the way holds in every build the
    /// code is in; where one stands under a `cfg`, every name on the way, in
    /// one build or another. Whether the original can be what a name in call
    /// position means is the caller's question (`CallTargetCollector::here`).
    /// Operation: bounded walk along the nearest bindings, no own calls.
    pub(in crate::adapters::analyzers::dry) fn through_renames(
        &self,
        name: &str,
        in_test: bool,
    ) -> Vec<String> {
        let mut names = vec![name.to_string()];
        let mut certain = true;
        for _ in 0..MOST_RENAMES {
            let last = names.last().cloned().unwrap_or_default();
            let places = self.places.get(&last).map_or(&[][..], Vec::as_slice);
            let nearest = places.iter().rev().map(|place| &self.bound[*place]);
            let mut nearest = nearest.filter(|bound| !bound.test_only || in_test);
            match nearest.next().and_then(|bound| bound.original.clone()) {
                Some(rename) if !names.contains(&rename.original) => {
                    certain &= rename.certain;
                    names.push(rename.original);
                }
                _ => break,
            }
        }
        match certain {
            true => names.split_off(names.len() - 1),
            false => names,
        }
    }

    /// Bind the renames of `node`, a `use` of a block or of a module in a
    /// body, to what they name.
    /// Operation: iteration, own call in the closure.
    pub(super) fn bind_renames(&mut self, node: &syn::ItemUse, test_only: bool) {
        let renames = use_tree::leaves(&node.tree).renames;
        // What `cfg` pruning left is in some builds and not in others.
        let conditional = node.attrs.iter().any(|attr| {
            let path = attr.path();
            path.is_ident("cfg") || path.is_ident("cfg_attr")
        });
        let mut bind = |(alias, original)| {
            let rename = Rename {
                original,
                certain: !conditional,
            };
            self.bind_rename(alias, rename, test_only)
        };
        renames.into_iter().for_each(&mut bind);
    }
}

/// What a rename names, and whether it holds in every build its code is in.
#[derive(Clone)]
pub(super) struct Rename {
    original: String,
    certain: bool,
}
