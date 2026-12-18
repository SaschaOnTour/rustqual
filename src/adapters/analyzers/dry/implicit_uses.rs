//! Uses only the call graph reads, because no name is called at them: there a
//! name too many silences a finding, and a missing one invents it.
//!
//! The methods of a foreign trait run without being named — `Display` when a
//! value is formatted, `Drop` at its end, `Index`, `From`, `Iterator`. So using
//! a type leads to its implementations of such traits. And what becomes of an
//! argument of an own macro is not followed, so it leads wherever the macro
//! does.

use proc_macro2::TokenStream;
use syn::visit::Visit;

use super::call_targets::CallTargetCollector;
use super::expr_shape::bare_path;
use super::macro_input::{macro_input, MacroInput};
use super::use_bindings::DeclaredNames;
use crate::adapters::shared::macro_declarations::declared_names;
use crate::adapters::shared::macro_tokens;

/// A type among the nodes of the call graph, kept apart from a function of the
/// same name.
/// Trivial: one format.
pub(super) fn type_node(name: impl std::fmt::Display) -> String {
    format!("type {name}")
}

/// What the item macro `name` is given, wherever it is invoked.
/// Trivial: one format.
pub(super) fn input_of(name: impl std::fmt::Display) -> String {
    format!("{name}!()")
}

/// The types the standard library gives every file. They lead nowhere: each test
/// handles some.
const STD_TYPES: [&str; 22] = [
    "bool", "char", "str", "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64",
    "i128", "isize", "f32", "f64", "String", "Vec", "Box", "Option", "Result",
];

/// The types the head of an `impl` block names.
#[derive(Default)]
struct TypesInHead(Vec<String>);

impl<'ast> Visit<'ast> for TypesInHead {
    fn visit_path(&mut self, node: &'ast syn::Path) {
        let name = node.segments.last().map(|s| s.ident.to_string());
        self.0.extend(name.filter(|name| name != "Self"));
        syn::visit::visit_path(self, node);
    }
}

/// The names that may be a type or function of the workspace among those an own
/// item macro is given. What is written out as items is walked as such.
/// Operation: filter, own call in the closure.
fn given_names(tokens: &TokenStream) -> Vec<String> {
    if syn::parse2::<syn::File>(tokens.clone()).is_ok() {
        return Vec::new();
    }
    let is_keyword = |name: &str| ["self", "Self", "crate", "super"].contains(&name);
    let is_std = |name: &str| STD_TYPES.contains(&name);
    let names = || macro_tokens::all_idents(tokens);
    names()
        .filter(|name| !is_std(name) && !is_keyword(name))
        .collect()
}

/// Whether `path` names a trait the workspace declares: by its bare name, or
/// through its own modules. `fmt::Write` is another than its own `Write`.
/// Operation: segment shape, no own calls.
fn is_own_trait(path: &syn::Path, declared: &DeclaredNames) -> bool {
    let first = path.segments.first().map(|s| s.ident.to_string());
    let local = first.is_some_and(|f| ["crate", "self", "super"].contains(&f.as_str()));
    let name = path.segments.last().map(|s| s.ident.to_string());
    (local || path.segments.len() == 1) && name.is_some_and(|name| declared.traits.contains(&name))
}

impl CallTargetCollector {
    /// The nodes that lead to the methods of an `impl` block: where its trait
    /// is foreign, the types in its head. Rust asks for one of the workspace
    /// there, and a value of it has to come first, so if one is known it alone
    /// counts. A trait of the workspace is called by name.
    /// Operation: filters, own calls in closures.
    fn implementors(&self, node: &syn::ItemImpl) -> Vec<String> {
        let is_own = |path: &syn::Path| is_own_trait(path, &self.declared);
        let foreign = node.trait_.as_ref().filter(|(_, path, _)| !is_own(path));
        let Some(of_trait) = foreign.and_then(|(_, path, _)| path.segments.last()) else {
            return Vec::new();
        };
        let mut head = TypesInHead::default();
        head.visit_path_arguments(&of_trait.arguments);
        head.visit_type(&node.self_ty);
        let mut names = head.0;
        let is_parameter = |name: &String| {
            let mut parameters = node.generics.type_params();
            parameters.any(|p| p.ident == *name)
        };
        names.retain(|name| !is_parameter(name));
        let known = |name: &&String| {
            let declared = &self.declared;
            declared.structs.contains(*name)
                || declared.enums.contains_key(*name)
                || declared.traits.contains(*name)
        };
        let of = |name: &String| type_node(name);
        let own: Vec<String> = names.iter().filter(known).map(of).collect();
        let unknown = names.iter().filter(|n| !STD_TYPES.contains(&n.as_str()));
        match own.is_empty() {
            true => unknown.map(of).collect(),
            false => own,
        }
    }

    /// Walk an `impl` block, knowing what leads to its methods.
    /// Integration: one field swapped around the walk.
    pub(super) fn of_one_impl(&mut self, node: &syn::ItemImpl) {
        let implementing = self.implementors(node);
        let outer = std::mem::replace(&mut self.implementing, implementing);
        syn::visit::visit_item_impl(self, node);
        self.implementing = outer;
    }

    /// Walk the declaration of a type: using it leads to what it is made of.
    /// Integration: one walk.
    pub(super) fn of_one_type(&mut self, name: &syn::Ident, inner: impl FnOnce(&mut Self)) {
        self.of_one_body(vec![type_node(name)], inner);
    }

    /// Walk an item of an `impl` block: its name leads there, and so does what
    /// leads to the block.
    /// Integration: one walk.
    pub(super) fn of_impl_item(&mut self, name: &syn::Ident, inner: impl FnOnce(&mut Self)) {
        let mut owners = self.implementing.clone();
        owners.push(name.to_string());
        self.of_one_body(owners, inner);
    }

    /// Walk a macro invocation that stands for items. What it declares leads to
    /// what it names; for an own macro so does every name it is given, since
    /// each may become the name of an item (`getter!(foo)`).
    /// Operation: owner selection around the walk, own calls in closures.
    pub(super) fn of_item_macro(&mut self, node: &syn::Macro, inner: impl FnOnce(&mut Self)) {
        let mut owners = declared_names(&node.tokens);
        owners.extend(self.implementing.iter().cloned());
        let name = node.path.segments.last().map(|s| s.ident.to_string());
        let own = name.filter(|name| self.own_macros.contains(name));
        let names = || given_names(&node.tokens);
        let given = own.as_ref().map(|_| names()).unwrap_or_default();
        owners.extend(own.map(input_of));
        owners.extend(given.iter().cloned());
        owners.extend(given.iter().map(type_node));
        let walk = |v: &mut Self| {
            v.of_one_body(owners, |v| {
                v.leads.extend(given);
                inner(v);
            });
        };
        walk(self);
    }

    /// The functions an own macro is handed by name: it may only spell them,
    /// which is why they are no use otherwise (see `macro_input`), or run them.
    /// Operation: filter over the input, own calls in closures.
    pub(super) fn lead_to_arguments(&mut self, node: &syn::Macro) {
        let name = node.path.segments.last().map(|s| s.ident.to_string());
        let own = name.is_some_and(|name| self.own_macros.contains(&name));
        if !own || self.surroundings.is_quotation() {
            return;
        }
        let read = || macro_input(node, &Default::default(), true);
        let exprs = match read() {
            MacroInput::Arguments(exprs) | MacroInput::Pieces(exprs, _) => exprs,
            _ => return,
        };
        let names_function = |path: &&syn::Path| self.may_name_function(path);
        let paths = exprs.iter().filter_map(bare_path).filter(names_function);
        let names: Vec<String> = paths
            .filter_map(|path| path.segments.last())
            .map(|segment| segment.ident.to_string())
            .collect();
        self.leads.extend(names.iter().map(type_node));
        self.leads.extend(names);
    }
}
