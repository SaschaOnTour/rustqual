//! In what context each name of a file stands: in test code, in a `use`, and in
//! the body of which declarations.

use std::collections::{BTreeMap, HashSet};

use proc_macro2::{Ident, TokenStream};
use quote::ToTokens;
use syn::visit::Visit;

use super::forms::Form;
use super::macro_names::{is_repeated, names_for, Reader};
use super::paths::form_of_path;
use super::scopes::Locals;
use crate::adapters::analyzers::dry::attribute_refs::attribute_refs;
use crate::adapters::analyzers::dry::split_names::{test_scoped_visits, SplitNames};
use crate::adapters::analyzers::dry::unseen_code::writes_unseen_code;
use crate::adapters::shared::cfg_test::{applied_metas, is_test_scope};
use crate::adapters::shared::item_shape::item_attrs;

/// A line, from 1, and a column, from 0 and counted in characters.
pub(crate) type Place = (usize, usize);

/// What is around a name.
#[derive(Clone, Copy, Default)]
struct Context {
    in_test: bool,
    in_use: bool,
    /// Whether the index may have one of several meanings here.
    is_ambiguous: bool,
    owner: Option<Owner>,
}

/// A declaration, by its number in `FileContexts::owners`.
#[derive(Clone, Copy)]
struct Owner(usize);

#[derive(Default)]
pub(super) struct FileContexts {
    contexts: BTreeMap<Place, Context>,
    /// Where each declaration that owns names is named, and the one around it.
    owners: Vec<(Place, Option<Owner>)>,
    /// What holds for a name no item mentions.
    in_test_file: bool,
    /// The functions an attribute macro gets to see. It may call them.
    pub(super) handed_to_macros: HashSet<Place>,
    /// What attributes name in ways of their own: serde's `with = "module"`.
    pub(super) named_by_attributes: HashSet<(String, Form)>,
}

impl FileContexts {
    /// Trivial: one walk.
    pub(super) fn of(file: &syn::File, in_test_file: bool, own_macros: &HashSet<String>) -> Self {
        let mut collector = Collector {
            own_macros: own_macros.clone(),
            ..Collector::default()
        };
        collector.names.in_test = in_test_file;
        collector.found.in_test_file = in_test_file;
        collector.visit_file(file);
        // Code a macro writes unseen in test code may name any declaration
        // of the file's test code.
        if writes_unseen_code(file, own_macros, in_test_file) {
            let found = &collector.found;
            let in_test = |place: &Place| {
                found
                    .contexts
                    .get(place)
                    .map_or(in_test_file, |c| c.in_test)
            };
            let declared = found.owners.iter().map(|(place, _)| *place);
            let declared: Vec<Place> = declared.filter(in_test).collect();
            collector.found.handed_to_macros.extend(declared);
        }
        collector.found
    }

    /// Trivial: lookup.
    fn at(&self, place: Place) -> Context {
        let elsewhere = Context {
            in_test: self.in_test_file,
            ..Context::default()
        };
        *self.contexts.get(&place).unwrap_or(&elsewhere)
    }

    /// An operator, which is no name, stands behind one.
    /// Operation: lookup of the last name up to there, no own calls.
    pub(super) fn in_test(&self, place: Place) -> bool {
        let before = self.contexts.range(..=place).next_back();
        before.map_or(self.in_test_file, |(_, context)| context.in_test)
    }

    /// Trivial: lookup.
    pub(super) fn in_use(&self, place: Place) -> bool {
        self.at(place).in_use
    }

    /// Trivial: lookup.
    pub(super) fn is_ambiguous(&self, place: Place) -> bool {
        self.at(place).is_ambiguous
    }

    /// Where the declarations around `place` are named, from the inside out. An
    /// `impl` block belongs to its type.
    /// Operation: walk up the owners, own call in the closure.
    pub(super) fn owners_of(&self, place: Place) -> impl Iterator<Item = Place> + '_ {
        let innermost = || self.at(place).owner;
        let mut next = innermost();
        std::iter::from_fn(move || {
            let (place, around) = self.owners[next?.0];
            next = around;
            Some(place)
        })
    }
}

/// Attributes that leave a function as it is.
const HARMLESS: [&str; 24] = [
    "allow",
    "automatically_derived",
    "cfg",
    "clippy",
    "cold",
    "coverage",
    "deny",
    "deprecated",
    "diagnostic",
    "doc",
    "expect",
    "forbid",
    "ignore",
    "inline",
    "instrument",
    "macro_use",
    "must_use",
    "path",
    "rustfmt",
    "should_panic",
    "target_feature",
    "test",
    "track_caller",
    "warn",
];

/// Whether a macro gets to see what carries `attrs`.
/// Operation: filter over the attributes, own call in the closure.
fn has_macro(attrs: &[syn::Attribute]) -> bool {
    let applied = |attr| applied_metas(attr);
    let is_harmless = |meta: &syn::Meta| {
        let mut ends = [meta.path().segments.first(), meta.path().segments.last()]
            .into_iter()
            .flatten();
        ends.any(|end| HARMLESS.iter().any(|name| end.ident == name))
    };
    let mut metas = attrs.iter().flat_map(applied);
    metas.any(|(meta, _)| !is_harmless(&meta))
}

/// Operation: path lookup, no own calls.
pub(super) fn last_ident(ty: &syn::Type) -> Option<&Ident> {
    match ty {
        syn::Type::Path(ty) => ty.path.segments.last().map(|segment| &segment.ident),
        _ => None,
    }
}

#[derive(Default)]
struct Collector {
    /// Keeps the switch between production and tests.
    names: SplitNames,
    found: FileContexts,
    in_use: bool,
    owner: Option<Owner>,
    /// In something an attribute macro gets to see.
    in_macro_input: bool,
    /// In something a macro writes out several times.
    is_repeated: bool,
    /// The names of the workspace's macros.
    own_macros: HashSet<String>,
    /// The locals of the function being walked.
    locals: Locals,
}

impl Collector {
    /// Operation: insert, own call in the closure.
    fn record(&mut self, ident: &Ident, is_ambiguous: bool) {
        let place = || place_of(ident);
        let context = Context {
            in_test: self.names.in_test,
            in_use: self.in_use,
            is_ambiguous: is_ambiguous || self.is_repeated,
            owner: self.owner,
        };
        self.found.contexts.insert(place(), context);
    }

    /// The names a macro gets.
    /// Integration: read them, record them.
    fn record_tokens(&mut self, tokens: &TokenStream, by: Reader) {
        let found = names_for(tokens, by, &self.own_macros, &self.locals);
        let mut record = |(name, is_ambiguous): (Ident, bool)| self.record(&name, is_ambiguous);
        found.into_iter().for_each(&mut record);
    }

    /// A test a macro gets is one, if the macro leaves it as it is.
    /// Operation: filter over the items, own calls in closures.
    fn record_tests_in(&mut self, tokens: &TokenStream) {
        let is_test = |item: &&syn::Item| {
            let is_fn = matches!(item, syn::Item::Fn(_));
            is_test_scope(item_attrs(item), is_fn)
        };
        let names = |item: &syn::Item| {
            let tokens = item.to_token_stream();
            names_for(&tokens, Reader::Rust, &HashSet::new(), &Locals::default())
        };
        let items = syn::parse2::<syn::File>(tokens.clone()).map(|file| file.items);
        let items = items.unwrap_or_default();
        for (name, _) in items.iter().filter(is_test).flat_map(names) {
            if let Some(context) = self.found.contexts.get_mut(&place_of(&name)) {
                context.in_test = true;
            }
        }
    }

    /// Walk what belongs to the declaration called `name`.
    /// Operation: set, walk, restore.
    fn inside(&mut self, name: &Ident, attrs: &[syn::Attribute], walk: impl FnOnce(&mut Self)) {
        let place = || place_of(name);
        let sees_macro = || (has_macro(attrs), is_repeated(attrs));
        let before = (self.owner, self.in_macro_input, self.is_repeated);
        let locals = self.locals.clone();
        self.found.owners.push((place(), self.owner));
        self.owner = Some(Owner(self.found.owners.len() - 1));
        let (sees_macro, is_repeated) = sees_macro();
        self.in_macro_input |= sees_macro;
        self.is_repeated |= is_repeated;
        walk(self);
        (self.owner, self.in_macro_input, self.is_repeated) = before;
        self.locals = locals;
    }

    /// Operation: conditional insert, own call in the closure.
    fn note_macro_input(&mut self, name: &Ident) {
        let place = || place_of(name);
        if self.in_macro_input {
            self.found.handed_to_macros.insert(place());
        }
    }
}

/// Trivial: conversion.
pub(crate) fn place_of(ident: &Ident) -> Place {
    let start = ident.span().start();
    (start.line, start.column)
}

impl<'ast> Visit<'ast> for Collector {
    test_scoped_visits!();

    fn visit_ident(&mut self, node: &'ast Ident) {
        self.record(node, false);
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        syn::visit::visit_macro(self, node);
        let name = node.path.segments.last().map(|s| s.ident.to_string());
        let reader = Reader::of_macro(&name.unwrap_or_default(), &self.own_macros);
        self.record_tokens(&node.tokens, reader);
        self.record_tests_in(&node.tokens);
    }

    /// `Ops { work }` may take a function for its field. The index only knows
    /// the field.
    fn visit_expr_struct(&mut self, node: &'ast syn::ExprStruct) {
        syn::visit::visit_expr_struct(self, node);
        let shorthand = node.fields.iter().filter(|f| f.colon_token.is_none());
        for field in shorthand {
            if let syn::Member::Named(name) = &field.member {
                let is_local = self.locals.are_behind(name);
                self.record(name, !is_local);
            }
        }
    }

    fn visit_attribute(&mut self, node: &'ast syn::Attribute) {
        syn::visit::visit_attribute(self, node);
        if let syn::Meta::List(list) = &node.meta {
            let reader = match list.path.is_ident("derive") {
                true => Reader::Rust,
                false => Reader::OwnMacro,
            };
            self.record_tokens(&list.tokens, reader);
        }
        for (meta, _) in applied_metas(node) {
            let refs = attribute_refs(&meta);
            let values = refs.values.iter().filter_map(last_of_path);
            let called = refs.called.into_iter().map(|name| (name, Form::Free));
            let named = values.chain(called);
            self.found.named_by_attributes.extend(named);
        }
    }

    fn visit_item_use(&mut self, node: &'ast syn::ItemUse) {
        self.in_use = true;
        syn::visit::visit_item_use(self, node);
        self.in_use = false;
    }

    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        let before = (self.in_macro_input, self.is_repeated);
        self.in_macro_input |= has_macro(&node.attrs);
        self.is_repeated |= is_repeated(&node.attrs);
        syn::visit::visit_item_mod(self, node);
        (self.in_macro_input, self.is_repeated) = before;
    }

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.inside(&node.sig.ident, &node.attrs, |this| {
            this.note_macro_input(&node.sig.ident);
            this.locals = Locals::of(&node.sig, &node.block);
            syn::visit::visit_item_fn(this, node);
        });
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        self.inside(&node.sig.ident, &node.attrs, |this| {
            this.note_macro_input(&node.sig.ident);
            this.locals = Locals::of(&node.sig, &node.block);
            syn::visit::visit_impl_item_fn(this, node);
        });
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        self.inside(&node.sig.ident, &node.attrs, |this| {
            let body = node.default.iter();
            body.for_each(|body| this.locals = Locals::of(&node.sig, body));
            syn::visit::visit_trait_item_fn(this, node);
        });
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        match last_ident(&node.self_ty) {
            Some(ty) => self.inside(ty, &node.attrs, |this| {
                syn::visit::visit_item_impl(this, node);
            }),
            None => syn::visit::visit_item_impl(self, node),
        }
    }

    fn visit_item_struct(&mut self, node: &'ast syn::ItemStruct) {
        self.inside(&node.ident, &[], |this| {
            syn::visit::visit_item_struct(this, node);
        });
    }

    fn visit_item_enum(&mut self, node: &'ast syn::ItemEnum) {
        self.inside(&node.ident, &[], |this| {
            syn::visit::visit_item_enum(this, node);
        });
    }

    fn visit_item_union(&mut self, node: &'ast syn::ItemUnion) {
        self.inside(&node.ident, &[], |this| {
            syn::visit::visit_item_union(this, node);
        });
    }
}

/// The function a value names: the last segment of a path.
/// Operation: one match, own call in the closure.
fn last_of_path(value: &syn::Expr) -> Option<(String, Form)> {
    let form = |path| form_of_path(path);
    match value {
        syn::Expr::Path(syn::ExprPath { path, .. }) => {
            let last = path.segments.last()?;
            Some((last.ident.to_string(), form(path)))
        }
        _ => None,
    }
}
