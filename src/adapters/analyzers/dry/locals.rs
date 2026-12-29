//! The local variables in scope while a body is walked.
//!
//! A bare path is usually a local, and only what no local explains can name a
//! function. Both mistakes cost: a local read as a function hides a dead one, a
//! function read as a local reports one in use. Where the source does not say
//! which it is, neither does the answer.

use std::collections::{HashMap, HashSet};

use syn::{Block, Item, Path, Stmt};

use crate::adapters::shared::{cfg_test, macro_tokens, use_tree};

/// The names in scope, innermost last.
#[derive(Default)]
pub(super) struct Locals {
    bound: Vec<Bound>,
    /// Where each name stands in `bound`.
    places: HashMap<String, Vec<usize>>,
}

/// Stands for whatever a `use m::*` brings in: it may shadow any name from
/// outside its block.
const GLOB: &str = "*";

struct Bound {
    name: String,
    /// Where a function a block declares stands: its line and column.
    at: Option<(usize, usize)>,
    /// Bound under `#[cfg(test)]`: production code after it does not see it.
    test_only: bool,
    names: Named,
}

/// What a name stands for.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Named {
    Function,
    /// A local, if the macro or the `cfg` that would bind it does.
    Unclear,
    /// A local, or of another crate: no function of the workspace.
    Local,
}

impl Locals {
    /// Operation: push and index, no own calls.
    pub(super) fn bind(&mut self, name: String, test_only: bool, names: Named) {
        self.bind_at(name, test_only, names, None);
    }

    /// `bind`, for a function a block declares at `at`.
    /// Operation: push and index, no own calls.
    fn bind_at(&mut self, name: String, test_only: bool, names: Named, at: Option<(usize, usize)>) {
        let place = self.bound.len();
        self.places.entry(name.clone()).or_default().push(place);
        self.bound.push(Bound {
            name,
            at,
            test_only,
            names,
        });
    }

    /// Where the function `name` means here stands, if a block declares it:
    /// the nearest binding decides, and anything but a function there, or a
    /// glob import nearer than it, leaves it unknown.
    /// Operation: backwards scan over the name's places, no own calls.
    pub(super) fn function_at(&self, name: &str, in_test: bool) -> Option<(usize, usize)> {
        let glob = self.places.get(GLOB).and_then(|places| places.last());
        let places = self.places.get(name).map_or(&[][..], Vec::as_slice);
        let bound = places.iter().rev().find(|place| {
            let bound = &self.bound[**place];
            !bound.test_only || in_test
        })?;
        let found = &self.bound[*bound];
        let shadowed = glob.is_some_and(|glob| glob > bound);
        (found.names == Named::Function && !shadowed).then_some(found.at)?
    }

    /// What an item declared in a body still sees: the functions and imports
    /// of the blocks around it, none of their variables.
    /// Operation: one filtered copy.
    pub(super) fn items(&self) -> Self {
        let mut items = Self::default();
        let functions = self.bound.iter().filter(|b| b.names == Named::Function);
        functions.for_each(|b| items.bind_at(b.name.clone(), b.test_only, b.names, b.at));
        items
    }

    /// What was bound since `depth` stands under `attrs`. A `cfg` other than
    /// plain `test` is absent from some builds, and there the name is the function's.
    /// Operation: attribute scan + update, own call in the closure.
    pub(super) fn bound_under(&mut self, attrs: &[syn::Attribute], depth: usize) {
        let is_test =
            |attr: &syn::Attribute| attr.parse_args().is_ok_and(|p: Path| p.is_ident("test"));
        let is_unsure = |attr: &syn::Attribute| attr.path().is_ident("cfg") && !is_test(attr);
        if attrs.iter().any(is_unsure) {
            let since = self.bound.iter_mut().skip(depth);
            since.for_each(|bound| bound.names = Named::Unclear);
        }
    }

    /// What `name` stands for here: the nearest binding that is sure decides,
    /// and an unclear one in front of a function leaves it open. So does a
    /// glob import in front of a local.
    /// Operation: backwards scan over the name's places, no own calls.
    pub(super) fn lookup(&self, name: &str, in_test: bool) -> Named {
        let places = |of: &str| self.places.get(of).map_or(&[][..], Vec::as_slice);
        let glob = places(GLOB).last();
        let mut unclear = false;
        for place in places(name).iter().rev() {
            let bound = &self.bound[*place];
            if bound.test_only && !in_test {
                continue;
            }
            match bound.names {
                Named::Local if glob < Some(place) => return Named::Local,
                Named::Local | Named::Unclear => unclear = true,
                Named::Function => break,
            }
        }
        if unclear {
            Named::Unclear
        } else {
            Named::Function
        }
    }

    /// The functions and imports of a block are in scope in all of it, in
    /// front of any local from outside.
    /// Operation: item dispatch, own calls in closures.
    pub(super) fn enter_block(&mut self, block: &Block) {
        let imported = |node: &syn::ItemUse| {
            let leaves = use_tree::leaves(&node.tree);
            let renamed = leaves.renames.into_iter().map(|(alias, _)| alias);
            let members = leaves.members.into_iter().map(|(member, _)| member);
            let globs = leaves.globs.into_iter().map(|_| GLOB.to_string());
            renamed.chain(members).chain(globs).collect()
        };
        let places = block_functions(block);
        for stmt in &block.stmts {
            let (names, at): (Vec<String>, _) = match stmt {
                Stmt::Item(Item::Fn(node)) => {
                    let name = node.sig.ident.to_string();
                    let at = places.get(&name).copied().flatten();
                    (vec![name], at)
                }
                Stmt::Item(Item::Use(node)) => (imported(node), None),
                _ => continue,
            };
            let mut add = |name| self.bind_at(name, false, Named::Function, at);
            names.into_iter().for_each(&mut add);
        }
    }

    /// A macro in statement position may bind any name it is given:
    /// `tokio::pin! { let stream = open(); }`, `bind!(work)`.
    /// Operation: bulk bind of what is not bound yet, own calls in closures.
    pub(super) fn after_macro(&mut self, node: &syn::Macro, in_test: bool) {
        let given: HashSet<String> = macro_tokens::all_idents(&node.tokens).collect();
        let called: HashSet<String> = macro_tokens::idents_in_call_position(&node.tokens).collect();
        given.difference(&called).for_each(|name| {
            if self.lookup(name, in_test) == Named::Function {
                self.bind(name.clone(), in_test, Named::Unclear);
            }
        });
    }

    /// Where the current scope ends on the stack.
    /// Operation: length, no own calls.
    pub(super) fn depth(&self) -> usize {
        self.bound.len()
    }

    /// Forget what was bound since `depth`.
    /// Operation: drain and un-index, no own calls.
    pub(super) fn leave(&mut self, depth: usize) {
        for bound in self.bound.drain(depth..) {
            if let Some(places) = self.places.get_mut(&bound.name) {
                places.pop();
            }
        }
    }
}

/// The functions `block` declares, by name, with the line and column of the
/// name, or `None` for a name declared twice: variants under different `cfg`s,
/// either of which a call may mean.
/// Operation: one fold over the statements.
pub(super) fn block_functions(block: &Block) -> HashMap<String, Option<(usize, usize)>> {
    let mut places = HashMap::new();
    for stmt in &block.stmts {
        if let Stmt::Item(Item::Fn(node)) = stmt {
            let start = node.sig.ident.span().start();
            let place = Some((start.line, start.column));
            let entry = places.entry(node.sig.ident.to_string());
            entry.and_modify(|at| *at = None).or_insert(place);
        }
    }
    places
}

/// The parameters a test framework fills by name: `#[rstest] fn t(store: Db)`
/// runs the fixture `store`. Empty for any other function.
/// Operation: attribute check + parameter names, own call in the closure.
pub(super) fn injected_fixtures(node: &syn::ItemFn) -> Vec<String> {
    let is_fixture = |attr: &syn::Attribute| {
        let name = attr.path().segments.last();
        name.is_some_and(|segment| segment.ident == "fixture")
    };
    let injected = cfg_test::has_test_attr(&node.attrs) || node.attrs.iter().any(is_fixture);
    let params = node.sig.inputs.iter().filter_map(|arg| match arg {
        syn::FnArg::Typed(param) => match &*param.pat {
            syn::Pat::Ident(pat) => Some(pat.ident.to_string()),
            _ => None,
        },
        syn::FnArg::Receiver(_) => None,
    });
    params.filter(|_| injected).collect()
}
