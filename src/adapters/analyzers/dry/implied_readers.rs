//! What reads a field without naming it: the derives and attributes of its type.

use proc_macro2::{TokenStream, TokenTree};
use quote::ToTokens;

use crate::adapters::shared::cfg_test::applied_metas;
use crate::adapters::shared::declared_field::ImpliedReader;
use crate::adapters::shared::macro_tokens::all_idents;
use crate::adapters::shared::text_names::placeholder_names;

/// Derives that fill, copy, describe or print a value, but do nothing with it.
/// Any other may read every field.
const READING_NOTHING: [&str; 25] = [
    "Arbitrary",
    "Args",
    "Clone",
    "Copy",
    "Debug",
    "Default",
    "Deserialize",
    "Eq",
    "Error",
    "FromArgs",
    "FromForm",
    "FromPyObject",
    "FromQueryResult",
    "FromRow",
    "JsonSchema",
    "Parser",
    "PartialEq",
    "Props",
    "Queryable",
    "Serialize",
    "Snafu",
    "Subcommand",
    "ToSchema",
    "TypedBuilder",
    "ValueEnum",
];

/// Attributes of a type that no macro puts something else in the place of: those
/// of the compiler and its tools, and those the derives above take.
const REPLACING_NOTHING: [&str; 39] = [
    "allow",
    "arbitrary",
    "arg",
    "argh",
    "automatically_derived",
    "builder",
    "cfg",
    "cfg_attr",
    "clap",
    "clippy",
    "command",
    "default",
    "deny",
    "deprecated",
    "derive",
    "diagnostic",
    "diesel",
    "doc",
    "error",
    "expect",
    "forbid",
    "group",
    "must_use",
    "non_exhaustive",
    "props",
    "proptest",
    "pyo3",
    "repr",
    "rustfmt",
    "schema",
    "schemars",
    "sea_orm",
    "serde",
    "serde_as",
    "serde_with",
    "snafu",
    "sqlx",
    "value",
    "warn",
];

/// Who reads a field because of the attributes `around` it and its own.
/// Operation: one condition after the other, own calls in closures.
pub(super) fn implied_reader(
    around: &[syn::Attribute],
    name: &syn::Ident,
    field: &syn::Field,
) -> ImpliedReader {
    let derived = || derives(around);
    let derives = derived();
    let derives_any = |names: &[&str]| derives.iter().any(|d| names.contains(&d.as_str()));
    let is_unknown = derives
        .iter()
        .any(|d| !READING_NOTHING.contains(&d.as_str()));
    let is_replaced = || {
        let first = |meta: &syn::Meta| meta.path().segments.first().map(|s| s.ident.to_string());
        let names = metas_of(around).into_iter();
        let mut names = names.filter_map(|meta| first(&meta));
        names.any(|name| !REPLACING_NOTHING.contains(&name.as_str()))
    };
    let is_written_out = || !is_skipped(&field.attrs);
    let is_source = || name == "source" || has_any(&field.attrs, &["source", "from", "backtrace"]);
    let has_layout = || has_layout(around);
    let names_it = || {
        let attrs = around.iter().chain(&field.attrs);
        let mut named = attrs.flat_map(names_in_attribute);
        named.any(|n| name == &n)
    };
    let is_unit = matches!(&field.ty, syn::Type::Tuple(ty) if ty.elems.is_empty());
    let is_marker =
        || is_unit || all_idents(&field.ty.to_token_stream()).any(|n| n == "PhantomData");
    let reads = [
        is_unknown,
        is_replaced(),
        derives_any(&["Serialize"]) && is_written_out(),
        derives_any(&["Error", "Snafu"]) && is_source(),
        has_layout(),
        names_it(),
        is_marker(),
    ];
    if reads.contains(&true) {
        ImpliedReader::Always
    } else if derives_any(&["PartialEq"]) {
        ImpliedReader::Comparison
    } else {
        ImpliedReader::Nobody
    }
}

/// What `attrs` put on the item outside of a test build.
/// Operation: filter, own call in the closure.
fn metas_of(attrs: &[syn::Attribute]) -> Vec<syn::Meta> {
    let applied = attrs.iter().flat_map(applied_metas);
    let in_production = applied.filter(|(_, in_test)| !in_test);
    in_production.map(|(meta, _)| meta).collect()
}

/// The derives, without their paths.
/// Operation: parse and project, own call in the closure.
fn derives(attrs: &[syn::Attribute]) -> Vec<String> {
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
fn has_any(attrs: &[syn::Attribute], names: &[&str]) -> bool {
    let metas = || metas_of(attrs);
    let mut metas = metas().into_iter();
    metas.any(|meta| names.iter().any(|name| meta.path().is_ident(name)))
}

/// The arguments of the attributes called `name`.
/// Operation: filter, own call in the closure.
fn arguments_of(attrs: &[syn::Attribute], name: &str) -> Vec<TokenStream> {
    let metas = || metas_of(attrs);
    let arguments = |meta| match meta {
        syn::Meta::List(list) if list.path.is_ident(name) => Some(list.tokens),
        _ => None,
    };
    metas().into_iter().filter_map(arguments).collect()
}

/// Whether serde leaves the field out when writing.
/// Operation: search for a word, own call in the closure.
fn is_skipped(attrs: &[syn::Attribute]) -> bool {
    let of_serde = || arguments_of(attrs, "serde");
    let mut words = of_serde().into_iter().flatten();
    let skips = |word: &str| word == "skip" || word == "skip_serializing";
    words.any(|token| matches!(token, TokenTree::Ident(word) if skips(&word.to_string())))
}

/// Whether someone else relies on how the type lies in memory.
/// Operation: search for a word, own call in the closure.
fn has_layout(attrs: &[syn::Attribute]) -> bool {
    const LAYOUTS: [&str; 4] = ["C", "packed", "simd", "transparent"];
    let of_repr = || arguments_of(attrs, "repr");
    let mut words = of_repr().into_iter().flatten();
    words.any(|token| matches!(token, TokenTree::Ident(word) if LAYOUTS.iter().any(|l| word == *l)))
}

/// Attributes that only describe the field, or are read as something else.
const NAMING_NOTHING: [&str; 7] = ["arg", "cfg", "clap", "command", "derive", "doc", "serde"];

/// The names an attribute like `#[error("no {path}", source.kind())]` may read.
/// In `name = "…"` it is a word of the attribute's own.
/// Operation: token walk, own call in the closure.
fn names_in_attribute(attr: &syn::Attribute) -> Vec<String> {
    let in_text = |text: String| placeholder_names(&text);
    let is_other = NAMING_NOTHING.iter().any(|name| attr.path().is_ident(name));
    let mut open = match &attr.meta {
        syn::Meta::List(list) if !is_other => vec![list.tokens.clone()],
        _ => Vec::new(),
    };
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
