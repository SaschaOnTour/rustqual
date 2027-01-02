//! Uses only the call graph reads, because no name is called at them: there a
//! name too many silences a finding, and a missing one invents it.
//!
//! The methods of a foreign trait run without being named — `Display` when a
//! value is formatted, `Drop` at its end, `Index`, `From`, `Iterator`. So using
//! a type leads to its implementations of such traits. And what becomes of an
//! argument of an own macro is not followed, so it leads wherever the macro
//! does.

use super::call_kinds::item_owners;
use crate::adapters::shared::declared_function::{scoped_key, CallForm};
use proc_macro2::TokenStream;
use syn::ext::IdentExt;
use syn::visit::Visit;

use super::body_uses::{invocation_of, Sets, TEST_CODE, WRITTEN_ITEM};
use super::call_targets::CallTargetCollector;
use super::expr_shape::bare_path;
use super::macro_input::{macro_input, MacroInput, Surroundings};
use super::use_bindings::DeclaredNames;
use crate::adapters::shared::macro_declarations::declared_names;
use crate::adapters::shared::macro_tokens;

/// A type among the nodes of the call graph, kept apart from a function of the
/// same name; `r#S` is `S`.
/// Trivial: one format.
pub(super) fn type_node(name: impl std::fmt::Display) -> String {
    let name = name.to_string();
    format!("type {}", name.trim_start_matches("r#"))
}

/// What a name handed to an own macro may be: a function, a macro, a type.
/// Operation: one condition over the formats, own calls in the operands.
fn nodes_of(name: &String) -> Vec<String> {
    let is_std = STD_TYPES.contains(&name.as_str());
    let of_type = || type_node(name);
    let mut nodes = vec![name.clone(), invocation_of(name)];
    nodes.extend((!is_std).then(of_type));
    nodes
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
        let name = node
            .segments
            .last()
            .map(|s| syn::ext::IdentExt::unraw(&s.ident).to_string());
        self.0.extend(name.filter(|name| name != "Self"));
        syn::visit::visit_path(self, node);
    }
}

/// The names that may be something of the workspace among those an own item
/// macro is given.
/// Operation: filter, own call in the closure.
fn given_names(tokens: &TokenStream) -> Vec<String> {
    let is_keyword = |name: &str| ["self", "Self", "crate", "super"].contains(&name);
    let names = || macro_tokens::all_idents(tokens);
    names().filter(|name| !is_keyword(name)).collect()
}

/// The nodes of the items a macro is handed written out.
/// Operation: selection by item kind, own calls in closures.
fn items_in(file: &syn::File, tokens: &TokenStream) -> Vec<String> {
    let of_type = |item: &syn::Item| match item {
        syn::Item::Struct(item) => Some(type_node(&item.ident)),
        syn::Item::Enum(item) => Some(type_node(&item.ident)),
        _ => None,
    };
    let types = file.items.iter().filter_map(of_type);
    let names = || declared_names(tokens);
    names().into_iter().chain(types).collect()
}

/// Whether `path` names a trait the workspace declares: by its bare name, or
/// through its own modules. `fmt::Write` is another than its own `Write`.
/// Operation: segment shape, no own calls.
fn is_own_trait(path: &syn::Path, declared: &DeclaredNames) -> bool {
    let first = path
        .segments
        .first()
        .map(|s| syn::ext::IdentExt::unraw(&s.ident).to_string());
    let local = first.is_some_and(|f| ["crate", "self", "super"].contains(&f.as_str()));
    let name = path
        .segments
        .last()
        .map(|s| syn::ext::IdentExt::unraw(&s.ident).to_string());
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
        let (own, others) = self.split_types(head.0, &node.generics);
        match own.is_empty() {
            true => others,
            false => own,
        }
    }

    /// The nodes of the types among `names` that the workspace declares, and of
    /// those it may have from a macro. A parameter is neither.
    /// Operation: filters, own calls in closures.
    fn split_types(
        &self,
        names: Vec<String>,
        generics: &syn::Generics,
    ) -> (Vec<String>, Vec<String>) {
        let is_parameter = |name: &String| generics.type_params().any(|p| p.ident == *name);
        let declared = &self.declared;
        let is_declared = |name: &String| {
            declared.structs.contains(name)
                || declared.enums.contains_key(name)
                || declared.traits.contains(name)
        };
        // The alias may be another file's, so a type of that name comes first.
        let original = |name: String| {
            if is_declared(&name) {
                return name;
            }
            let mut renames = declared.renames.iter();
            let renamed = renames.find(|(alias, _)| *alias == name);
            renamed.map_or(name, |(_, original)| original.clone())
        };
        let names = names.into_iter().filter(|name| !is_parameter(name));
        let names = names.map(original);
        let (own, others): (Vec<String>, Vec<String>) = names.partition(is_declared);
        let unknown = others.iter().filter(|n| !STD_TYPES.contains(&n.as_str()));
        let of = |name: &String| type_node(name);
        (own.iter().map(of).collect(), unknown.map(of).collect())
    }

    /// `type Other = R;` makes an `impl` for `Other` one for `R`.
    /// Operation: one record, own calls in closures.
    pub(super) fn lead_to_alias(&mut self, node: &syn::ItemType) {
        let behind = || {
            let mut types = TypesInHead::default();
            types.visit_type(&node.ty);
            self.split_types(types.0, &node.generics).0
        };
        let owners = behind();
        let alias = || type_node(&node.ident);
        let record = |v: &mut Self| v.of_one_body(owners, |v| v.leads.extend([alias()]));
        record(self);
    }

    /// Walk an `impl` block, knowing what leads to its methods. Inside a
    /// body the header of an inherent `impl` names its type, which the body
    /// does not use by that: that name is dropped (`items_alone`), so the
    /// methods are reached where they are called. A trait `impl` is kept as
    /// it is: implementing a trait is using it.
    /// Integration: one field swapped around the walk.
    pub(super) fn of_one_impl(&mut self, node: &syn::ItemImpl) {
        let implementing = self.implementors(node);
        let outer = std::mem::replace(&mut self.implementing, implementing);
        match self.in_body && node.trait_.is_none() {
            true => self.items_alone(node),
            false => syn::visit::visit_item_impl(self, node),
        }
        self.implementing = outer;
    }

    /// An inherent `impl` block in a body without the use of its own type:
    /// the rest of its header (a const generic argument, a generic bound) is
    /// used as anywhere.
    /// Operation: the header walked into sets, the type's name forgotten.
    fn items_alone(&mut self, node: &syn::ItemImpl) {
        let header = |v: &mut Self| {
            node.attrs.iter().for_each(|a| v.visit_attribute(a));
            v.visit_generics(&node.generics);
            v.visit_type(&node.self_ty);
        };
        let mut used = self.in_own_sets(header);
        if let syn::Type::Path(own) = &*node.self_ty {
            let segments = own.path.segments.iter().rev().take(2);
            let own: Vec<String> = segments
                .map(|s| syn::ext::IdentExt::unraw(&s.ident).to_string())
                .collect();
            used.types.retain(|t| !own.contains(t));
        }
        self.absorb_sets(used);
        let items = node.items.iter();
        items.for_each(|item| self.visit_impl_item(item));
    }

    /// Walk the declaration of a type: using it leads to what it is made of.
    /// Integration: one walk.
    pub(super) fn of_one_type(&mut self, name: &syn::Ident, inner: impl FnOnce(&mut Self)) {
        self.of_one_body(vec![type_node(name)], inner);
    }

    /// Walk an item of an `impl` block: its name leads there, and so does what
    /// leads to the block.
    /// Integration: one walk.
    pub(super) fn of_impl_item(
        &mut self,
        name: &syn::Ident,
        form: CallForm,
        inner: impl FnOnce(&mut Self),
    ) {
        let (owners, at) = self.impl_item_owners(name, form);
        self.of_one_function(owners, at, inner);
    }

    /// What leads to an item of an `impl` block, and where its name stands.
    /// Operation: owner selection, no own calls.
    fn impl_item_owners(&self, name: &syn::Ident, form: CallForm) -> (Vec<String>, (usize, usize)) {
        let mut owners = self.implementing.clone();
        owners.extend(item_owners(name, form));
        // A function of an `impl` a block declares is also reached by its key.
        let start = name.span().start();
        let at = (start.line, start.column);
        if self.locals.declares(at) {
            owners.push(scoped_key(&name.unraw().to_string(), &self.file, at));
        }
        (owners, at)
    }

    /// Walk an associated `const` or `type`: what names its type leads there.
    /// In test code or a helper file it is reached by its name alone, as a
    /// `const` there is (see `of_one_value`).
    /// Operation: owner selection around the walk, own calls in closures.
    pub(super) fn of_associated(&mut self, name: &syn::Ident, inner: impl FnOnce(&mut Self)) {
        let (owners, _) = self.impl_item_owners(name, CallForm::Associated);
        match self.reached_by_name() {
            true => self.of_a_helper(inner, |own: &Sets| own.record(owners, None)),
            false => self.of_impl_item(name, CallForm::Associated, inner),
        }
    }

    /// Walk a macro invocation that stands for items. What it declares leads to
    /// what it names; for an own macro so does every name it is given, since
    /// each may become the name of an item (`getter!(foo)`). What is written
    /// out as items is walked as such. A macro that writes tests may use there
    /// alone what it is given.
    /// Operation: owner selection around the walk, own calls in closures.
    pub(super) fn of_item_macro(&mut self, node: &syn::Macro, inner: impl FnOnce(&mut Self)) {
        let tokens = &node.tokens;
        let items = syn::parse2::<syn::File>(tokens.clone()).ok();
        let unless_items = |names: &dyn Fn() -> Vec<String>| match items {
            Some(_) => Vec::new(),
            None => names(),
        };
        let mut owners = unless_items(&|| declared_names(tokens));
        owners.extend(self.implementing.iter().cloned());
        let name = node
            .path
            .segments
            .last()
            .map(|s| syn::ext::IdentExt::unraw(&s.ident).to_string());
        let own = name.filter(|name| self.own_macros.names.contains(name));
        let mut leads = Vec::new();
        let outer = self.surroundings;
        let record = |v: &mut Self, owners, leads: Vec<String>| {
            v.of_one_body(owners, |v| v.leads.extend(leads));
        };
        let written_out = || items.iter().flat_map(|file| items_in(file, tokens));
        if let Some(name) = own {
            let given = unless_items(&|| given_names(tokens));
            leads.extend(given.iter().flat_map(nodes_of));
            owners.extend(leads.iter().cloned());
            owners.push(input_of(&name));
            let in_production = (!self.names.in_test).then(|| WRITTEN_ITEM.to_string());
            leads.extend(in_production.clone());
            // The macro may add something to them.
            let added = in_production.into_iter().chain([invocation_of(&name)]);
            record(self, written_out().collect(), added.collect());
            if self.own_macros.writing_tests.contains(&name) {
                owners.push(TEST_CODE.to_string());
                self.surroundings = Surroundings::Attribute;
            }
        }
        let walk = |v: &mut Self| {
            v.of_one_body(owners, |v| {
                v.leads.extend(leads);
                inner(v);
            });
        };
        walk(self);
        self.surroundings = outer;
    }

    /// The functions an own macro is handed by name: it may only spell them,
    /// which is why they are no use otherwise (see `macro_input`), or run them.
    /// Operation: filter over the input, own calls in closures.
    pub(super) fn lead_to_arguments(&mut self, node: &syn::Macro) {
        let name = node
            .path
            .segments
            .last()
            .map(|s| syn::ext::IdentExt::unraw(&s.ident).to_string());
        let own = name.is_some_and(|name| self.own_macros.names.contains(&name));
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
        let paths: Vec<&syn::Path> = paths.collect();
        let record = |path: &&syn::Path| self.record_handed_to_macro(path);
        paths.iter().for_each(record);
        let names = paths.iter().filter_map(|path| path.segments.last());
        let names = names.map(|segment| syn::ext::IdentExt::unraw(&segment.ident).to_string());
        self.leads.extend(names.flat_map(|name| nodes_of(&name)));
    }
}
