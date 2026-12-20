//! The pages of a dioxus router, which its `enum Route` names.

use syn::punctuated::Punctuated;
use syn::Token;

use super::call_targets::CallTargetCollector;
use crate::adapters::shared::cfg_test::applied_metas;
use crate::adapters::shared::macro_tokens::all_idents;

/// An attribute, and whether only a test build has it.
type Applied = (syn::Meta, bool);

/// Operation: one pass, own call hidden in it.
fn applied(attrs: &[syn::Attribute]) -> Vec<Applied> {
    attrs.iter().flat_map(applied_metas).collect()
}

/// Operation: search, own call in the closure.
fn derives_routable((meta, _): &Applied) -> bool {
    let is_routable = |list: &syn::MetaList| all_idents(&list.tokens).any(|n| n == "Routable");
    let list = meta.require_list().ok();
    list.is_some_and(|list| list.path.is_ident("derive") && is_routable(list))
}

/// `Comp` of `#[route("/", pages::Comp)]` and `#[layout(Comp)]`.
/// Operation: search in the arguments, no own calls.
fn page_named_by(meta: &syn::Meta) -> Option<String> {
    let parse = Punctuated::<syn::Expr, Token![,]>::parse_terminated;
    let args = meta.require_list().ok()?.parse_args_with(parse).ok()?;
    args.iter().find_map(|arg| match arg {
        syn::Expr::Path(page) => Some(page.path.segments.last()?.ident.to_string()),
        _ => None,
    })
}

/// The components of a variant, and whether only a test build renders them: the
/// one each `#[route]` names, or else the one called like the variant, and its
/// layouts. A router may have another route in each build.
/// Operation: one pass over the attributes, own calls in closures.
fn pages_of(variant: &syn::Variant) -> Vec<(String, bool)> {
    let own = || variant.ident.to_string();
    let metas = || applied(&variant.attrs);
    let page = |meta: &syn::Meta| page_named_by(meta);
    let mut pages = Vec::new();
    let mut has_route = false;
    for (meta, test_only) in metas() {
        if meta.path().is_ident("route") {
            has_route = true;
            pages.push((page(&meta).unwrap_or_else(own), test_only));
        } else if meta.path().is_ident("layout") {
            pages.extend(page(&meta).map(|page| (page, test_only)));
        }
    }
    pages.extend((!has_route).then(|| (own(), false)));
    pages
}

impl CallTargetCollector {
    /// A router's `enum Route` renders the components it names. They need no
    /// attribute of their own where they take no props. It is no use by the
    /// type: a test that reads a `Route` from a URL renders no page.
    /// Operation: one pass over the names, own calls in closures.
    pub(super) fn record_routes(&mut self, node: &syn::ItemEnum) {
        let is_router = || applied(&node.attrs).iter().any(derives_routable);
        let pages = || node.variants.iter().flat_map(pages_of);
        if !is_router() {
            return;
        }
        let in_test = self.names.in_test;
        for (page, test_only) in pages() {
            self.possible.in_test = in_test || test_only;
            self.possible.record_head(page);
        }
    }
}
