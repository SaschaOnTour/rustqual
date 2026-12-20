//! Names that stand for a type of another name.

use std::collections::{HashMap, HashSet};

use syn::visit::Visit;

use super::contexts::last_ident;
use super::forms::is_type_name;
use crate::adapters::analyzers::dry::use_bindings::generated_items;

/// What each name may stand for, by the last name of the path given for it.
/// `None` for what cannot be told: a parameter, an array, `Self`.
type Targets = HashMap<String, HashSet<Option<String>>>;

#[derive(Default)]
pub(super) struct Aliases {
    names: Targets,
    /// The variants that are imported, each with its enum, which nothing names
    /// then, and whether a `pub use` exports it.
    variants: HashSet<(String, String, bool)>,
}

/// `use of::name`, or `use of::*` without a name.
struct Import {
    name: Option<String>,
    of: String,
    is_exported: bool,
}

impl Aliases {
    /// Operation: one walk, then the variants among the imports, own calls in
    /// closures.
    pub(super) fn of(parsed: &[(String, String, syn::File)]) -> Self {
        let mut collector = Collector::default();
        let mut walk = |file| collector.visit_file(file);
        parsed.iter().for_each(|(_, _, file)| walk(file));
        let Collector {
            mut aliases,
            imports,
            declared,
            ..
        } = collector;
        let originals = |name| aliases.originals_of(name);
        let mut variants = HashSet::new();
        for import in &imports {
            let is_meant = |name: &&String| import.name.as_ref().is_none_or(|n| n == *name);
            for of in originals(&import.of) {
                let meant = declared.get(of).into_iter().flatten().filter(is_meant);
                variants.extend(meant.map(|v| (v.clone(), of.to_string(), import.is_exported)));
            }
        }
        aliases.variants = variants;
        aliases
    }

    /// Whether `name` may be another one for `owner`, which may be one itself
    /// (`use a::Shape as Other; impl Other`), or for a module if there is no
    /// owner.
    /// Operation: walk along the aliases, own calls in closures.
    pub(super) fn may_stand_for(&self, name: &str, owner: Option<&str>) -> bool {
        let is_type = |name: &str| is_type_name(name);
        let owners = owner.map(|owner| self.originals_of(owner));
        if owners.as_ref().is_some_and(|owners| owners.contains(name)) {
            return true;
        }
        let mut seen = HashSet::new();
        let mut open = vec![name];
        while let Some(name) = open.pop() {
            for target in self.names.get(name).into_iter().flatten() {
                let Some(target) = target else {
                    return true;
                };
                let is_module = !is_type(target);
                let is_owner = |owners: &HashSet<&str>| owners.contains(target.as_str());
                if owners.as_ref().map_or(is_module, is_owner) {
                    return true;
                }
                if seen.insert(target) {
                    open.push(target);
                }
            }
        }
        false
    }

    /// `name`, and what it is known to stand for.
    /// Operation: walk along the aliases, no own calls.
    pub(super) fn originals_of<'a>(&'a self, name: &'a str) -> HashSet<&'a str> {
        let mut found = HashSet::from([name]);
        let mut open = vec![name];
        while let Some(name) = open.pop() {
            let targets = self.names.get(name).into_iter().flatten().flatten();
            let new = targets.filter(|target| found.insert(target.as_str()));
            open.extend(new.map(String::as_str));
        }
        found
    }

    /// The `names`, and what else each goes by: `use work as __work`.
    /// Operation: fixpoint, no own calls.
    pub(super) fn names_for<'a>(&'a self, names: &HashSet<&'a str>) -> HashSet<&'a str> {
        let mut found = names.clone();
        loop {
            let means_one = |targets: &HashSet<Option<String>>| {
                let mut targets = targets.iter().flatten();
                targets.any(|target| found.contains(target.as_str()))
            };
            let others = self.names.iter().filter(|(_, targets)| means_one(targets));
            let others: Vec<&str> = others.map(|(name, _)| name.as_str()).collect();
            let before = found.len();
            found.extend(others);
            if found.len() == before {
                return found;
            }
        }
    }

    /// The names of the imported variants of an enum that goes by one of the
    /// `names`, or only of the exported ones.
    /// Operation: filter, own call in the closure.
    pub(super) fn variants_of<'a>(
        &'a self,
        names: &HashSet<&'a str>,
        exported: bool,
    ) -> HashSet<&'a str> {
        let all_names = |names| self.names_for(names);
        let imported = self.variants.iter();
        let imported = imported.filter(|(_, of, is_exported)| {
            names.contains(of.as_str()) && (*is_exported || !exported)
        });
        all_names(&imported.map(|(variant, ..)| variant.as_str()).collect())
    }

    /// Trivial: insert.
    fn add(&mut self, name: &str, target: Option<&str>) {
        let targets = self.names.entry(name.to_string()).or_default();
        targets.insert(target.map(str::to_string));
    }
}

/// A name without the `r#` of a raw one.
/// Trivial: conversion.
fn plain(name: &syn::Ident) -> String {
    name.to_string().trim_start_matches("r#").to_string()
}

/// Reads the names that stand for others.
#[derive(Default)]
struct Collector {
    aliases: Aliases,
    imports: Vec<Import>,
    /// Whether the `use` being walked is one that exports.
    in_export: bool,
    /// The variants of the enums of a name.
    declared: HashMap<String, Vec<String>>,
    /// The type of the `impl` block being walked.
    of_impl: Option<syn::Ident>,
}

impl Collector {
    /// Operation: conversion, own call in the closure.
    fn add(&mut self, name: &syn::Ident, target: Option<&syn::Ident>) {
        let plain = |name: &syn::Ident| plain(name);
        let target = target.map(plain);
        self.aliases.add(&plain(name), target.as_deref());
    }

    /// What `use Shape::{self as Form, Circle, Square as S}` says about `Shape`.
    /// Operation: walk over the tree, own calls in closures.
    fn add_members(&mut self, of: &syn::Ident, tree: &syn::UseTree) {
        let mut names = Vec::new();
        let mut open = vec![tree];
        let mut alias = |name| self.add(name, Some(of));
        while let Some(tree) = open.pop() {
            match tree {
                syn::UseTree::Name(node) => names.push(Some(&node.ident)),
                syn::UseTree::Rename(node) if node.ident == "self" => alias(&node.rename),
                syn::UseTree::Rename(node) => names.push(Some(&node.ident)),
                syn::UseTree::Group(group) => open.extend(&group.items),
                syn::UseTree::Glob(_) => names.push(None),
                syn::UseTree::Path(_) => {}
            }
        }
        // Nothing uses itself, and `Level` has a variant `String` at times.
        let is_own = self.of_impl.as_ref() == Some(of);
        let imports = names.into_iter().filter(|_| !is_own).map(|name| Import {
            name: name.map(plain),
            of: plain(of),
            is_exported: self.in_export,
        });
        self.imports.extend(imports);
    }

    /// Operation: one match, own call in the closure.
    fn add_type(&mut self, name: &syn::Ident, ty: &syn::Type) {
        let mut add = |target| self.add(name, target);
        match ty {
            syn::Type::Path(ty) if ty.qself.is_none() => {
                let last = ty.path.segments.last().map(|last| &last.ident);
                add(last.filter(|name| *name != "Self"));
            }
            _ => add(None),
        }
    }
}

impl<'ast> Visit<'ast> for Collector {
    fn visit_use_path(&mut self, node: &'ast syn::UsePath) {
        self.add_members(&node.ident, &node.tree);
        syn::visit::visit_use_path(self, node);
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        let of = last_ident(&node.self_ty).cloned();
        let before = std::mem::replace(&mut self.of_impl, of);
        syn::visit::visit_item_impl(self, node);
        self.of_impl = before;
    }

    fn visit_item_use(&mut self, node: &'ast syn::ItemUse) {
        self.in_export = !matches!(node.vis, syn::Visibility::Inherited);
        syn::visit::visit_item_use(self, node);
        self.in_export = false;
    }

    /// `macro_rules! alias { () => { use a::Shape as Form; } }`
    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        let items = generated_items(node);
        items.iter().for_each(|file| self.visit_file(file));
    }

    fn visit_item_enum(&mut self, node: &'ast syn::ItemEnum) {
        let of = plain(&node.ident);
        let variants = node.variants.iter().map(|v| plain(&v.ident));
        self.declared.entry(of).or_default().extend(variants);
        syn::visit::visit_item_enum(self, node);
    }

    fn visit_item_type(&mut self, node: &'ast syn::ItemType) {
        self.add_type(&node.ident, &node.ty);
    }

    fn visit_impl_item_type(&mut self, node: &'ast syn::ImplItemType) {
        self.add_type(&node.ident, &node.ty);
    }

    fn visit_use_rename(&mut self, node: &'ast syn::UseRename) {
        // `Shape::{self as Form}` is read with the path around it.
        if node.ident != "self" {
            self.add(&node.rename, Some(&node.ident));
        }
    }

    fn visit_type_param(&mut self, node: &'ast syn::TypeParam) {
        self.add(&node.ident, None);
    }
}
