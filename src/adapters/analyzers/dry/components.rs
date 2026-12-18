//! Function components (yew, leptos): an attribute macro turns the function
//! into a type, under a name of its own, which rustqual does not expand.

use std::collections::HashSet;

use syn::visit::Visit;

use super::call_targets::CallTargetCollector;
use super::macro_syntax::readable_pieces;
use super::use_bindings::widen_by;
use crate::adapters::shared::cfg_test::{applied_metas, has_cfg_test, has_test_attr};
use crate::adapters::shared::item_shape::item_attrs;
use crate::adapters::shared::macro_tokens::{only_spells, recover_exprs, tag_names};
use crate::adapters::shared::use_tree::{leaves, UseLeaves};

/// The attributes that make a function a component (yew, stylist, leptos).
const COMPONENT_ATTRIBUTES: [&str; 4] = [
    "component",
    "function_component",
    "styled_component",
    "island",
];

/// leptos's options of its attribute; yew takes the same words as names.
const LEPTOS_OPTIONS: [&str; 2] = ["transparent", "lazy"];

/// A name a component goes by, and whether only a test build gives it.
pub(crate) type ComponentName = (String, bool);

/// The names `node` may go by as a component: its own, the one an attribute
/// gives (`#[component(Comp)]`), and leptos's PascalCase where that gives none.
/// Empty when no component attribute is there. Which framework it is does not
/// show: an option of leptos counts as a name too, and a yew component without
/// one may be PascalCase. A name too many only silences.
/// Operation: attribute scan, own calls in closures.
pub(crate) fn component_names(node: &syn::ItemFn) -> Vec<ComponentName> {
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

/// The components a macro renders as tags: in its markup, and in that of the
/// macros in the Rust inside it, as in
/// `html! { <ul>{ for rows.map(|x| html! { <Row {x} /> }) }</ul> }`.
/// Integration: the walk below.
pub(crate) fn rendered_tags(node: &syn::Macro) -> Vec<String> {
    let mut tags = RenderedTags::default();
    tags.visit_macro(node);
    tags.0
}

#[derive(Default)]
struct RenderedTags(Vec<String>);

impl<'ast> Visit<'ast> for RenderedTags {
    /// Markup that is only spelled renders nothing, and what reads as Rust
    /// (`dbg!(Result::<Error, u8>::Err(0))`) is no markup. A body is walked
    /// whole: `recover_exprs` leaves its items out.
    /// Operation: parse attempts in order, own calls in the branches.
    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        if only_spells(node) {
            return;
        }
        let tokens = &node.tokens;
        if let Ok(body) = syn::parse2::<syn::Block>(quote::quote! { { #tokens } }) {
            return self.visit_block(&body);
        }
        let mut exprs = recover_exprs(tokens);
        if exprs.is_empty() {
            let (pieces, markup) = readable_pieces(tokens);
            self.0.extend(tag_names(&markup));
            exprs = pieces;
        }
        exprs.iter().for_each(|expr| self.visit_expr(expr));
    }
}

/// Operation: last segment check, no own calls.
fn is_component_attribute(meta: &syn::Meta) -> bool {
    let last = meta.path().segments.last();
    last.is_some_and(|last| COMPONENT_ATTRIBUTES.iter().any(|name| last.ident == name))
}

/// `Comp` of `#[component(Comp)]`.
/// Operation: argument parse, no own calls.
fn given_name(meta: &syn::Meta) -> Option<String> {
    let list = meta.require_list().ok()?;
    let name = list.parse_args::<syn::Ident>().ok()?;
    Some(name.to_string())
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
