//! The local variables in scope while a body is walked.
//!
//! A bare path is usually a local, and only what no local explains can name a
//! function. Both mistakes cost: a local read as a function hides a dead one, a
//! function read as a local reports one in use. Where the source does not say
//! which it is, neither does the answer.

use std::collections::HashSet;

use syn::{Block, Item, Stmt};

use crate::adapters::shared::{cfg_test, macro_tokens, use_tree};

/// The names in scope, innermost last.
#[derive(Default)]
pub(super) struct Locals {
    bound: Vec<Bound>,
    /// How sure the pattern being walked binds — see `bound_under`.
    binds: Option<Named>,
}

/// Stands for whatever a `use m::*` brings in: it may shadow any name from
/// outside its block.
const GLOB: &str = "*";

struct Bound {
    name: String,
    /// Bound under `#[cfg(test)]`: production code after it does not see it.
    test_only: bool,
    names: Named,
}

/// What a bare name stands for.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Named {
    Function,
    /// A local, if the macro or the `cfg` that would bind it does.
    Unclear,
    Local,
}

impl Locals {
    /// A name a pattern binds.
    /// Integration: the state of the pattern, then the push.
    pub(super) fn bind_pattern(&mut self, name: String, test_only: bool) {
        self.bind(name, test_only, self.binds.unwrap_or(Named::Local));
    }

    /// Start a pattern under `attrs`; returns the state to `resume` after it.
    /// Integration: state swap.
    pub(super) fn pattern_under(&mut self, attrs: &[syn::Attribute]) -> Option<Named> {
        self.binds.replace(bound_under(attrs))
    }

    /// Operation: store, no own calls.
    pub(super) fn resume(&mut self, outer: Option<Named>) {
        self.binds = outer;
    }

    /// Operation: push, no own calls.
    fn bind(&mut self, name: String, test_only: bool, names: Named) {
        self.bound.push(Bound {
            name,
            test_only,
            names,
        });
    }

    /// What `name` stands for here: the nearest binding that is sure decides,
    /// and an unclear one in front of a function leaves it open.
    /// Operation: backwards scan, no own calls.
    pub(super) fn lookup(&self, name: &str, in_test: bool) -> Named {
        let mut unclear = false;
        let mut behind_glob = false;
        for bound in self.bound.iter().rev() {
            behind_glob |= bound.name == GLOB;
            if bound.name != name || (bound.test_only && !in_test) {
                continue;
            }
            match bound.names {
                Named::Unclear => unclear = true,
                Named::Local if behind_glob => unclear = true,
                Named::Local => return Named::Local,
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
        for stmt in &block.stmts {
            let names: Vec<String> = match stmt {
                Stmt::Item(Item::Fn(node)) => vec![node.sig.ident.to_string()],
                Stmt::Item(Item::Use(node)) => imported(node),
                _ => continue,
            };
            let mut add = |name| self.bind(name, false, Named::Function);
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
    /// Operation: truncate, no own calls.
    pub(super) fn leave(&mut self, depth: usize) {
        self.bound.truncate(depth);
    }
}

/// What a `let` or a parameter with these attributes binds. A `cfg` other than
/// `test` is absent from some builds, and there the name is the function's.
/// Operation: attribute scan, own call in the closure.
fn bound_under(attrs: &[syn::Attribute]) -> Named {
    let is_test = |attr| cfg_test::has_cfg_test(std::slice::from_ref(attr));
    let unclear = attrs
        .iter()
        .any(|attr| attr.path().is_ident("cfg") && !is_test(attr));
    if unclear {
        Named::Unclear
    } else {
        Named::Local
    }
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
