//! Function components (yew, leptos): an attribute macro turns the function
//! into a type, under a name of its own, which rustqual does not expand.

use std::collections::HashSet;

use syn::visit::Visit;

use super::use_bindings::widen_by;
use crate::adapters::shared::cfg_test::{applied_metas, has_cfg_test};
use crate::adapters::shared::item_shape::item_attrs;
use crate::adapters::shared::use_tree::{leaves, UseLeaves};

/// The attributes that make a function a component (yew, stylist, leptos).
const COMPONENT_ATTRIBUTES: [&str; 4] = [
    "component",
    "function_component",
    "styled_component",
    "island",
];

/// What leptos takes as an option of its attribute, not as a name.
const COMPONENT_OPTIONS: [&str; 2] = ["transparent", "lazy"];

/// The names a component attribute gives `node` beside its own, `None` when it
/// has none: yew's `#[component(Comp)] fn build()` is the type `Comp`, and
/// leptos makes `MyCard` of a snake-case `fn my_card`. Under a `cfg_attr` too,
/// whatever its condition: a name too many only silences.
/// Operation: attribute scan, own calls in closures.
pub(super) fn component_names(node: &syn::ItemFn) -> Option<Vec<String>> {
    let is_component = |meta: &syn::Meta| {
        let last = meta.path().segments.last();
        last.is_some_and(|segment| COMPONENT_ATTRIBUTES.iter().any(|a| segment.ident == a))
    };
    let metas = node.attrs.iter().flat_map(applied_metas);
    let components: Vec<syn::Meta> = metas.map(|(meta, _)| meta).filter(is_component).collect();
    if components.is_empty() {
        return None;
    }
    let given = components.iter().filter_map(|meta| match meta {
        syn::Meta::List(list) => list.parse_args::<syn::Ident>().ok(),
        _ => None,
    });
    let is_option = |name: &String| COMPONENT_OPTIONS.contains(&name.as_str());
    let mut names: Vec<String> = given.map(|name| name.to_string()).collect();
    names.retain(|name| !is_option(name));
    let own = node.sig.ident.to_string();
    let pascal = |name: &str| pascal_case(name);
    if names.is_empty() && is_snake_case(&own) {
        names.push(pascal(&own));
    }
    Some(names)
}

/// What a component attribute does to `node`'s name, as the `use build as
/// Comp` it amounts to.
/// Operation: one projection, own call in the operand.
pub(super) fn component_rename(node: &syn::ItemFn) -> UseLeaves {
    let original = node.sig.ident.to_string();
    let names = component_names(node).unwrap_or_default().into_iter();
    let aliases = names.filter(|alias| *alias != original);
    UseLeaves {
        renames: aliases.map(|alias| (alias, original.clone())).collect(),
        ..Default::default()
    }
}

/// Lower case, digits and underscores, as leptos asks before it renames.
/// Operation: character check, no own calls.
fn is_snake_case(name: &str) -> bool {
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
    name.chars().all(allowed) && name.chars().any(|c| c.is_ascii_lowercase())
}

/// Operation: word split and join, no own calls.
fn pascal_case(name: &str) -> String {
    let capitalised = |word: &str| {
        let mut chars = word.chars();
        let first = chars.next().map(|c| c.to_ascii_uppercase());
        first.into_iter().chain(chars).collect::<String>()
    };
    name.split('_').map(capitalised).collect()
}

/// The names of the workspace's function components: their own, those their
/// attribute gives, and the aliases a `use` gives one of those. A type of such
/// a name may stand for the function. Kept apart by where the component is
/// compiled: one in a test module is no type of a production build.
#[derive(Default)]
pub(super) struct Components {
    production: HashSet<String>,
    tests: HashSet<String>,
}

impl Components {
    /// Operation: two lookups, no own calls.
    pub(super) fn may_name(&self, name: &str, in_test: bool) -> bool {
        self.production.contains(name) || (in_test && self.tests.contains(name))
    }
}

/// Aliases of either context count: one too many only silences.
/// Integration: the walk, then the widening.
pub(super) fn collect_components(
    parsed: &[(String, String, syn::File)],
    cfg_test_files: &HashSet<String>,
) -> Components {
    let mut collector = ComponentCollector::default();
    for (path, _, file) in parsed {
        collector.in_test = cfg_test_files.contains(path);
        collector.visit_file(file);
    }
    let aliased: Vec<(String, String)> = collector
        .renames
        .into_iter()
        .map(|(alias, original)| (original, alias))
        .collect();
    let aliased: Vec<&(String, String)> = aliased.iter().collect();
    let mut found = collector.found;
    widen_by(&mut found.production, &aliased);
    widen_by(&mut found.tests, &aliased);
    found
}

#[derive(Default)]
struct ComponentCollector {
    found: Components,
    /// Every `use … as`, (alias, original).
    renames: Vec<(String, String)>,
    in_test: bool,
}

impl<'ast> Visit<'ast> for ComponentCollector {
    /// Operation: context switch around the default walk.
    fn visit_item(&mut self, node: &'ast syn::Item) {
        let outer = self.in_test;
        self.in_test |= has_cfg_test(item_attrs(node));
        syn::visit::visit_item(self, node);
        self.in_test = outer;
    }

    /// Operation: one optional extend, then the default walk.
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        if let Some(names) = component_names(node) {
            let found = &mut self.found;
            let set = if self.in_test {
                &mut found.tests
            } else {
                &mut found.production
            };
            set.extend(names.into_iter().chain([node.sig.ident.to_string()]));
        }
        syn::visit::visit_item_fn(self, node);
    }

    /// Operation: one extend, no own calls beyond the leaves.
    fn visit_item_use(&mut self, node: &'ast syn::ItemUse) {
        self.renames.extend(leaves(&node.tree).renames);
    }
}
