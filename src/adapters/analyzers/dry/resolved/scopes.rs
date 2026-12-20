//! Where the locals of a function can be meant.

use std::collections::HashSet;

use proc_macro2::Ident;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};

use super::contexts::{place_of, Place};

/// The locals of a function, each with the place it is bound at and
/// the end of what it is bound in.
#[derive(Clone, Default)]
pub(super) struct Locals(Vec<(String, Place, Place)>);

impl Locals {
    /// Whether one of them is what `name` means where it stands.
    /// Operation: search, own call in the closure.
    pub(super) fn are_behind(&self, name: &Ident) -> bool {
        let place = || place_of(name);
        let at = place();
        let is_meant =
            |(local, from, to): &(String, Place, Place)| name == local && *from <= at && at <= *to;
        self.0.iter().any(is_meant)
    }

    /// What a function binds, its parameters included. It does not see those of
    /// the function around it.
    /// Trivial: one walk.
    pub(super) fn of(sig: &syn::Signature, body: &syn::Block) -> Self {
        let mut bound = Bound {
            start: None,
            end: end_of(body),
            is_conditional: false,
            conditional: HashSet::new(),
            locals: Self::default(),
        };
        bound.visit_signature(sig);
        bound.visit_block(body);
        bound.locals
    }
}

/// Operation: conversion, no own calls.
fn end_of(node: &impl Spanned) -> Place {
    let end = node.span().end();
    (end.line, end.column)
}

struct Bound {
    /// Where a name can be meant from, if that is not its own place.
    start: Option<Place>,
    /// Where what is being walked ends.
    end: Place,
    /// Whether the `let` being walked stands behind a `cfg`.
    is_conditional: bool,
    /// The names bound by one so far, and the end of what they are bound in.
    conditional: HashSet<(String, Place)>,
    locals: Locals,
}

impl Bound {
    /// Operation: set, walk, restore.
    fn within(&mut self, end: Place, walk: impl FnOnce(&mut Self)) {
        let before = std::mem::replace(&mut self.end, end);
        walk(self);
        self.end = before;
    }

    /// Walk a pattern whose names are bound at `start`.
    /// Operation: set, walk, restore.
    fn bind(&mut self, pat: &syn::Pat, start: Place) {
        let before = self.start.replace(start);
        self.visit_pat(pat);
        self.start = before;
    }
}

/// What ends with a node cannot be meant behind it.
macro_rules! ends_with_it {
    ($($visit:ident: $node:ty),* $(,)?) => {
        $(fn $visit(&mut self, node: &'ast $node) {
            self.within(end_of(node), |this| visit::$visit(this, node));
        })*
    };
}

impl<'ast> Visit<'ast> for Bound {
    ends_with_it!(
        visit_block: syn::Block,
        visit_arm: syn::Arm,
        visit_item_fn: syn::ItemFn,
        visit_impl_item_fn: syn::ImplItemFn,
        visit_expr_closure: syn::ExprClosure,
        visit_expr_while: syn::ExprWhile,
    );

    fn visit_local(&mut self, node: &'ast syn::Local) {
        self.is_conditional = node.attrs.iter().any(|attr| attr.path().is_ident("cfg"));
        self.bind(&node.pat, end_of(node));
        self.is_conditional = false;
        node.init
            .iter()
            .for_each(|init| self.visit_local_init(init));
    }

    fn visit_expr_let(&mut self, node: &'ast syn::ExprLet) {
        self.bind(&node.pat, end_of(node));
        self.visit_expr(&node.expr);
    }

    fn visit_expr_for_loop(&mut self, node: &'ast syn::ExprForLoop) {
        self.within(end_of(node), |this| {
            this.bind(&node.pat, end_of(&node.expr))
        });
        self.visit_expr(&node.expr);
        self.visit_block(&node.body);
    }

    fn visit_expr_if(&mut self, node: &'ast syn::ExprIf) {
        self.within(end_of(&node.then_branch), |this| {
            this.visit_expr(&node.cond)
        });
        self.visit_block(&node.then_branch);
        let otherwise = node.else_branch.iter();
        otherwise.for_each(|(_, node)| self.visit_expr(node));
    }

    fn visit_pat_ident(&mut self, node: &'ast syn::PatIdent) {
        let place = || place_of(&node.ident);
        let from = self.start.unwrap_or_else(place);
        let name = node.ident.to_string();
        // Behind a `cfg` the name may mean what is outside, but not if there are
        // two: one is for the other builds.
        let is_first = self.is_conditional && self.conditional.insert((name.clone(), self.end));
        if !is_first {
            self.locals.0.push((name, from, self.end));
        }
        visit::visit_pat_ident(self, node);
    }
}
