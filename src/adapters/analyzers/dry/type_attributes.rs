//! Reading the attributes of a type and of its fields.

use proc_macro2::{TokenStream, TokenTree};

use crate::adapters::shared::cfg_test::applied_metas;
use crate::adapters::shared::text_names::placeholder_names;

/// What `attrs` put on the item outside of a test build.
/// Operation: filter, own call in the closure.
pub(super) fn metas_of(attrs: &[syn::Attribute]) -> Vec<syn::Meta> {
    let applied = attrs.iter().flat_map(applied_metas);
    let in_production = applied.filter(|(_, in_test)| !in_test);
    in_production.map(|(meta, _)| meta).collect()
}

/// The derives, without their paths.
/// Operation: parse and project, own call in the closure.
pub(super) fn derives(attrs: &[syn::Attribute]) -> Vec<String> {
    let metas = || metas_of(attrs);
    let paths = syn::punctuated::Punctuated::<syn::Path, syn::Token![,]>::parse_terminated;
    let lists = metas().into_iter().filter_map(|meta| match meta {
        syn::Meta::List(list) if list.path.is_ident("derive") => list.parse_args_with(paths).ok(),
        _ => None,
    });
    let last = |path: syn::Path| path.segments.last().map(|s| s.ident.to_string());
    lists.flatten().filter_map(last).collect()
}

/// Operation: filter, own call in the closure.
pub(super) fn has_any(attrs: &[syn::Attribute], names: &[&str]) -> bool {
    let metas = || metas_of(attrs);
    let mut metas = metas().into_iter();
    metas.any(|meta| names.iter().any(|name| meta.path().is_ident(name)))
}

/// The arguments of the attributes called `name`.
/// Operation: filter, own call in the closure.
pub(super) fn arguments_of(attrs: &[syn::Attribute], name: &str) -> Vec<TokenStream> {
    let metas = || metas_of(attrs);
    let arguments = |meta| match meta {
        syn::Meta::List(list) if list.path.is_ident(name) => Some(list.tokens),
        _ => None,
    };
    metas().into_iter().filter_map(arguments).collect()
}

/// When the compiler applies the attribute: `feature = "serde"` for
/// `#[cfg_attr(feature = "serde", …)]`, `None` if always.
/// Operation: cut at the first comma, no own calls.
pub(super) fn condition_of(attr: &syn::Attribute) -> Option<String> {
    let syn::Meta::List(list) = &attr.meta else {
        return None;
    };
    let is_comma = |token: &TokenTree| matches!(token, TokenTree::Punct(p) if p.as_char() == ',');
    let tokens = list.tokens.clone().into_iter();
    let condition = || tokens.take_while(|token| !is_comma(token));
    let is_conditional = list.path.is_ident("cfg_attr");
    is_conditional.then(|| condition().collect::<TokenStream>().to_string())
}

/// Attributes that only describe the field, or are read as something else.
const NAMING_NOTHING: [&str; 13] = [
    "allow", "arg", "cfg", "clap", "command", "deny", "derive", "doc", "expect", "forbid", "repr",
    "serde", "warn",
];

/// The names an attribute like `#[error("no {path}", source.kind())]` may read.
/// In `name = "…"` it is a word of the attribute's own.
/// Operation: token walk, own call in the closure.
pub(super) fn names_in_attribute(attr: &syn::Attribute) -> Vec<String> {
    let in_text = |text: String| placeholder_names(&text);
    let metas = || metas_of(std::slice::from_ref(attr));
    let is_other = |list: &syn::MetaList| NAMING_NOTHING.iter().any(|n| list.path.is_ident(n));
    let lists = metas().into_iter().filter_map(|meta| match meta {
        syn::Meta::List(list) if !is_other(&list) => Some(list.tokens),
        _ => None,
    });
    let mut open: Vec<TokenStream> = lists.collect();
    let mut found = Vec::new();
    while let Some(tokens) = open.pop() {
        let tokens: Vec<TokenTree> = tokens.into_iter().collect();
        let is_key = |at: usize| {
            let next = tokens.get(at + 1);
            matches!(next, Some(TokenTree::Punct(p)) if p.as_char() == '=')
        };
        for (at, token) in tokens.iter().enumerate() {
            match token {
                TokenTree::Literal(text) => found.extend(in_text(text.to_string())),
                TokenTree::Ident(name) if !is_key(at) => found.push(name.to_string()),
                TokenTree::Group(group) => open.push(group.stream()),
                _ => {}
            }
        }
    }
    found
}
