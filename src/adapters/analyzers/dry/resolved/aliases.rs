//! Names that stand for a type of another name.

use std::collections::{HashMap, HashSet};

use syn::visit::Visit;

use super::contexts::last_ident;
use super::forms::is_type_name;

/// What each name may stand for, by the last name of the path given for it.
/// `None` for what cannot be told: a parameter, an array, `Self`.
type Targets = HashMap<String, HashSet<Option<String>>>;

#[derive(Default)]
pub(super) struct Aliases {
    names: Targets,
    /// The variants that are imported, each with its enum, which nothing names
    /// then.
    variants: HashSet<(String, String)>,
}

impl Aliases {
    /// Operation: one walk, then what the globs import, own calls in closures.
    pub(super) fn of(parsed: &[(String, String, syn::File)]) -> Self {
        let mut collector = Collector::default();
        let mut walk = |file| collector.visit_file(file);
        parsed.iter().for_each(|(_, _, file)| walk(file));
        let Collector {
            mut aliases,
            globs,
            declared,
            ..
        } = collector;
        let originals = |name| aliases.originals_of(name);
        let of_globs: HashSet<&str> = globs.iter().flat_map(|name| originals(name)).collect();
        let imported = declared.iter();
        let imported = imported.filter(|(_, of)| of_globs.contains(of.as_str()));
        let imported: Vec<_> = imported.cloned().collect();
        aliases.variants.extend(imported);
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
    /// `names`.
    /// Operation: filter, own call in the closure.
    pub(super) fn variants_of<'a>(&'a self, names: &HashSet<&'a str>) -> HashSet<&'a str> {
        let all_names = |names| self.names_for(names);
        let imported = self.variants.iter();
        let imported = imported.filter(|(_, of)| names.contains(of.as_str()));
        all_names(&imported.map(|(variant, _)| variant.as_str()).collect())
    }

    /// Trivial: insert, without the `r#` of a raw name.
    fn add(&mut self, name: &str, target: Option<&str>) {
        let plain = |name: &str| name.trim_start_matches("r#").to_string();
        let targets = self.names.entry(plain(name)).or_default();
        targets.insert(target.map(plain));
    }
}

/// Reads the names that stand for others.
#[derive(Default)]
struct Collector {
    aliases: Aliases,
    /// The types whose variants are imported all at once.
    globs: HashSet<String>,
    /// Every variant, and its enum.
    declared: Vec<(String, String)>,
    /// The type of the `impl` block being walked.
    of_impl: Option<syn::Ident>,
}

impl Collector {
    /// Operation: conversion, own call in the closure.
    fn add(&mut self, name: &syn::Ident, target: Option<&syn::Ident>) {
        let mut add = |name: &str, target: Option<&str>| self.aliases.add(name, target);
        let target = target.map(ToString::to_string);
        add(&name.to_string(), target.as_deref());
    }

    /// What `use Shape::{self as Form, Circle, Square as S}` says about `Shape`.
    /// Operation: walk over the tree, own calls in closures.
    fn add_members(&mut self, of: &syn::Ident, tree: &syn::UseTree) {
        // Nothing uses itself, and `Level` has a variant `String` at times.
        let is_own = self.of_impl.as_ref() == Some(of);
        let is_type = is_type_name(&of.to_string()) && !is_own;
        let mut names = Vec::new();
        let mut globs = false;
        let mut open = vec![tree];
        let mut alias = |name| self.add(name, Some(of));
        while let Some(tree) = open.pop() {
            match tree {
                syn::UseTree::Name(node) => names.push(&node.ident),
                syn::UseTree::Rename(node) if node.ident == "self" => alias(&node.rename),
                syn::UseTree::Rename(node) => names.push(&node.ident),
                syn::UseTree::Group(group) => open.extend(&group.items),
                syn::UseTree::Glob(_) => globs = true,
                syn::UseTree::Path(_) => {}
            }
        }
        let names = names.into_iter().filter(|name| is_type && *name != "self");
        let names = names.map(|name| (name.to_string(), of.to_string()));
        self.aliases.variants.extend(names);
        self.globs
            .extend((globs && !is_own).then(|| of.to_string()));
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

    fn visit_item_enum(&mut self, node: &'ast syn::ItemEnum) {
        let of = node.ident.to_string();
        let variants = node.variants.iter().map(|v| v.ident.to_string());
        let variants = variants.map(|variant| (variant, of.clone()));
        self.declared.extend(variants);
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
