//! Names that stand for a type of another name.

use std::collections::{HashMap, HashSet};

use syn::visit::Visit;

use super::forms::is_type_name;

/// What each name may stand for, by the last name of the path given for it.
/// `None` for what cannot be told: a parameter, an
/// array, `Self`.
#[derive(Default)]
pub(super) struct Aliases(HashMap<String, HashSet<Option<String>>>);

impl Aliases {
    /// Trivial: one walk.
    pub(super) fn of(parsed: &[(String, String, syn::File)]) -> Self {
        let mut found = Self::default();
        let files = parsed.iter();
        files.for_each(|(_, _, file)| found.visit_file(file));
        found
    }

    /// Whether `name` may be another one for `owner`, or for a module if there
    /// is no owner.
    /// Operation: walk along the aliases, no own calls.
    pub(super) fn may_stand_for(&self, name: &str, owner: Option<&str>) -> bool {
        let is_type = |name: &str| is_type_name(name);
        let mut seen = HashSet::new();
        let mut open = vec![name];
        while let Some(name) = open.pop() {
            for target in self.0.get(name).into_iter().flatten() {
                let Some(target) = target else {
                    return true;
                };
                let is_module = !is_type(target);
                if owner.map_or(is_module, |owner| owner == target) {
                    return true;
                }
                if seen.insert(target) {
                    open.push(target);
                }
            }
        }
        false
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
            let others = self.0.iter().filter(|(_, targets)| means_one(targets));
            let others: Vec<&str> = others.map(|(name, _)| name.as_str()).collect();
            let before = found.len();
            found.extend(others);
            if found.len() == before {
                return found;
            }
        }
    }

    /// Trivial: insert.
    fn add(&mut self, name: &syn::Ident, target: Option<&syn::Ident>) {
        let targets = self.0.entry(name.to_string()).or_default();
        targets.insert(target.map(ToString::to_string));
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

impl<'ast> Visit<'ast> for Aliases {
    fn visit_item_type(&mut self, node: &'ast syn::ItemType) {
        self.add_type(&node.ident, &node.ty);
    }

    fn visit_impl_item_type(&mut self, node: &'ast syn::ImplItemType) {
        self.add_type(&node.ident, &node.ty);
    }

    fn visit_use_rename(&mut self, node: &'ast syn::UseRename) {
        let target = Some(&node.ident).filter(|name| *name != "self");
        self.add(&node.rename, target);
    }

    fn visit_type_param(&mut self, node: &'ast syn::TypeParam) {
        self.add(&node.ident, None);
    }
}
