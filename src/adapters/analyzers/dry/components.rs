//! Function components (yew, leptos): an attribute macro turns the function
//! into a type, under a name of its own, which rustqual does not expand.

use std::collections::HashSet;

use syn::visit::Visit;

use super::call_targets::CallTargetCollector;
use super::use_bindings::widen_by;
use crate::adapters::shared::cfg_test::{applied_metas, has_cfg_test, has_test_attr};
use crate::adapters::shared::item_shape::item_attrs;
use crate::adapters::shared::macro_tokens::all_idents;
use crate::adapters::shared::use_tree::{leaves, UseLeaves};

/// The attributes that make a type of a function: a component (yew, stylist,
/// leptos) or a server function (leptos).
const COMPONENT_ATTRIBUTES: [&str; 5] = [
    "component",
    "function_component",
    "styled_component",
    "island",
    "server", // `#[server] fn add_todo`, used as `ServerAction::<AddTodo>`
];

/// leptos's options of its attribute; yew takes the same words as names.
const LEPTOS_OPTIONS: [&str; 2] = ["transparent", "lazy"];

/// A name a component goes by, and whether only a test build gives it.
type ComponentName = (String, bool);

/// The names `node` may go by as a component: its own, the one an attribute
/// gives (`#[component(Comp)]`), and leptos's PascalCase where that gives none.
/// Empty when no component attribute is there. Which framework it is does not
/// show: an option of leptos counts as a name too, and a yew component without
/// one may be PascalCase. A name too many only silences.
/// Operation: attribute scan, own calls in closures.
fn component_names(node: &syn::ItemFn) -> Vec<ComponentName> {
    let own = node.sig.ident.to_string();
    let renamed = pascal_case(&own);
    let names = |(meta, test_only): (syn::Meta, bool)| {
        let given = given_name(&meta);
        let is_option = |name: &String| LEPTOS_OPTIONS.contains(&name.as_str());
        let pascal = given.iter().all(is_option).then(|| renamed.clone());
        [given, pascal, Some(own.clone())].map(|name| name.map(|name| (name, test_only)))
    };
    let metas = node.attrs.iter().flat_map(applied_metas);
    let of_components = metas.filter(|(meta, _)| is_component_attribute(meta));
    of_components.flat_map(names).flatten().collect()
}

/// Operation: last segment check, no own calls.
fn is_component_attribute(meta: &syn::Meta) -> bool {
    let last = meta.path().segments.last();
    last.is_some_and(|last| COMPONENT_ATTRIBUTES.iter().any(|name| last.ident == name))
}

/// `Comp` of `#[component(Comp)]`, `#[server(Comp, "/api")]` and
/// `#[server(prefix = "/api", name = Comp)]`.
/// Operation: token scan, no own calls.
fn given_name(meta: &syn::Meta) -> Option<String> {
    let tokens = meta.require_list().ok()?.tokens.clone().into_iter();
    let args: Vec<String> = tokens.map(|token| token.to_string()).collect();
    let args: Vec<&[String]> = args.split(|arg| arg == ",").collect();
    let named = args.iter().find_map(|arg| match arg {
        [key, equals, name] if key == "name" && equals == "=" => Some(name),
        _ => None,
    });
    let given = named.or(match args.first()? {
        [name] => Some(name),
        _ => None,
    });
    given
        .filter(|name| syn::parse_str::<syn::Ident>(name).is_ok())
        .cloned()
}

/// leptos's name for a snake-case function: `my_card` → `MyCard`.
/// Operation: capitalise and join, no own calls.
fn pascal_case(name: &str) -> String {
    let capitalised = |word: &str| {
        let mut chars = word.chars();
        let first = chars.next().into_iter().flat_map(char::to_uppercase);
        first.collect::<String>() + chars.as_str()
    };
    name.split('_').map(capitalised).collect()
}

impl CallTargetCollector {
    /// What the attributes do to `node`'s name, as the `use build as Comp` it
    /// amounts to; a name only a test build gives serves only tests.
    /// Operation: context switch around each record.
    pub(super) fn record_component_renames(&mut self, node: &syn::ItemFn) {
        let original = node.sig.ident.to_string();
        let outer = self.names.in_test;
        for (alias, test_only) in component_names(node) {
            if alias != original {
                self.names.in_test = outer || test_only;
                self.names.record_use(UseLeaves {
                    renames: vec![(alias, original.clone())],
                    ..Default::default()
                });
            }
        }
        self.names.in_test = outer;
    }

    /// A router's `enum Route` renders the components its variants are called
    /// after and those `#[route("/", Comp)]` and `#[layout(Comp)]` name. They
    /// need no attribute of their own where they take no props. It is no use by
    /// the type: a test that reads a `Route` from a URL renders no page.
    /// Operation: filter over the names, own calls in closures.
    pub(super) fn record_routes(&mut self, node: &syn::ItemEnum) {
        let words = |attrs: &[syn::Attribute]| -> Vec<String> {
            let lists = attrs
                .iter()
                .filter_map(|attr| attr.meta.require_list().ok());
            lists.flat_map(|list| all_idents(&list.tokens)).collect()
        };
        let derives = node.attrs.iter().filter(|a| a.path().is_ident("derive"));
        let derived = derives.flat_map(|attr| words(std::slice::from_ref(attr)));
        if !derived.into_iter().any(|name| name == "Routable") {
            return;
        }
        let of_variant = |variant: &syn::Variant| {
            let mut names = words(&variant.attrs);
            names.push(variant.ident.to_string());
            names
        };
        let named = node.variants.iter().flat_map(of_variant);
        let in_test = self.names.in_test;
        let is_page = |name: &String| {
            name.starts_with(char::is_uppercase) || self.components.may_name(name, in_test)
        };
        let components = named.filter(is_page);
        self.possible.in_test = in_test;
        components.for_each(|name| self.possible.record_head(name));
    }
}

/// The names of the workspace's function components, and the aliases a `use`
/// gives one of those. A type of such a name may stand for the function. Kept
/// apart by build: what a test module, a test function, a test's import or a
/// `cfg_attr(test, …)` names is no type of a production build.
#[derive(Default)]
pub(super) struct Components {
    production: HashSet<String>,
    /// Those of a test build, the production ones included.
    tests: HashSet<String>,
}

impl Components {
    /// Operation: one lookup, no own calls.
    pub(super) fn may_name(&self, name: &str, in_test: bool) -> bool {
        let names = if in_test {
            &self.tests
        } else {
            &self.production
        };
        names.contains(name)
    }
}

/// Integration: the walk, then the widening by each build's imports.
pub(super) fn collect_components(
    parsed: &[(String, String, syn::File)],
    cfg_test_files: &HashSet<String>,
) -> Components {
    let mut collector = ComponentCollector::default();
    for (path, _, file) in parsed {
        collector.in_test = cfg_test_files.contains(path);
        collector.visit_file(file);
    }
    let mut found = collector.found;
    let production: Vec<&(String, String)> = collector.aliased.iter().collect();
    let tests: Vec<_> = production
        .iter()
        .copied()
        .chain(&collector.test_aliased)
        .collect();
    found.tests.extend(found.production.iter().cloned());
    widen_by(&mut found.production, &production);
    widen_by(&mut found.tests, &tests);
    found
}

#[derive(Default)]
struct ComponentCollector {
    found: Components,
    /// Every `use … as` of production code, (original, alias).
    aliased: Vec<(String, String)>,
    test_aliased: Vec<(String, String)>,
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

    /// Operation: one insert per name, then the walk in the body's context.
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        for (name, test_only) in component_names(node) {
            let set = if self.in_test || test_only {
                &mut self.found.tests
            } else {
                &mut self.found.production
            };
            set.insert(name);
        }
        let outer = self.in_test;
        self.in_test |= has_test_attr(&node.attrs);
        syn::visit::visit_item_fn(self, node);
        self.in_test = outer;
    }

    /// Operation: one extend, own call in the operand.
    fn visit_item_use(&mut self, node: &'ast syn::ItemUse) {
        let renames = leaves(&node.tree).renames.into_iter();
        let aliased = if self.in_test {
            &mut self.test_aliased
        } else {
            &mut self.aliased
        };
        aliased.extend(renames.map(|(alias, original)| (original, alias)));
    }
}
