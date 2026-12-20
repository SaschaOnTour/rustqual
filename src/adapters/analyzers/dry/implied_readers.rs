//! What reads a field without naming it: the derives and attributes of its type.

use proc_macro2::TokenTree;
use syn::ext::IdentExt;

use super::type_attributes::{
    arguments_of, condition_of, derives, has_any, metas_of, names_in_attribute,
};
use crate::adapters::shared::declared_field::ImpliedReader;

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
    let is_written_out = || !is_skipped(around, &field.attrs);
    let is_source = || name == "source" || has_any(&field.attrs, &["source", "from", "backtrace"]);
    let has_layout = || has_layout(around);
    let names_it = || {
        let attrs = around.iter().chain(&field.attrs);
        let mut named = attrs.flat_map(names_in_attribute);
        let name = name.unraw().to_string();
        named.any(|n| name == n.trim_start_matches("r#"))
    };
    let is_marker = || holds_nothing(&field.ty);
    let is_passed_on = || is_passed_on(around);
    let reads = [
        is_unknown,
        is_replaced(),
        derives_any(&["Serialize"]) && is_written_out(),
        derives_any(&["Error", "Snafu"]) && (is_source() || is_passed_on()),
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

/// `PhantomData`, `()`, and what is made of nothing else.
/// Operation: one match, recursion in the closure.
fn holds_nothing(ty: &syn::Type) -> bool {
    let inner = |ty| holds_nothing(ty);
    match ty {
        syn::Type::Path(ty) => {
            let last = ty.path.segments.last();
            last.is_some_and(|s| s.ident == "PhantomData")
        }
        syn::Type::Tuple(ty) => ty.elems.iter().all(inner),
        syn::Type::Array(ty) => inner(&ty.elem),
        _ => false,
    }
}

/// Whether serde leaves the field out in every build that writes the type. Where
/// a feature brings the `derive`, it may also bring the `skip`.
/// Operation: search for a word, own calls in closures.
fn is_skipped(around: &[syn::Attribute], own: &[syn::Attribute]) -> bool {
    let condition = |attr: &syn::Attribute| condition_of(attr);
    let writes = |attr: &syn::Attribute| {
        derives(std::slice::from_ref(attr)).contains(&"Serialize".to_string())
    };
    let words = |attr: &syn::Attribute| arguments_of(std::slice::from_ref(attr), "serde");
    let written: Vec<_> = around.iter().filter(|a| writes(a)).map(condition).collect();
    let is_in_each_build = |attr: &&syn::Attribute| {
        let skipped = condition(attr);
        skipped.is_none() || written.iter().all(|written| *written == skipped)
    };
    let attrs = around.iter().chain(own).filter(is_in_each_build);
    let mut words = attrs.flat_map(words).flatten();
    let skips = |word: &str| word == "skip" || word == "skip_serializing";
    words.any(|token| matches!(token, TokenTree::Ident(word) if skips(&word.to_string())))
}

/// Whether an error hands on what it holds: `#[error(transparent)]`, or
/// `#[error(fmt = show)]` to a function.
/// Operation: search for a word, own call in the closure.
fn is_passed_on(attrs: &[syn::Attribute]) -> bool {
    let of_errors = || ["error", "snafu"].map(|name| arguments_of(attrs, name));
    let mut words = of_errors().into_iter().flatten().flatten();
    words.any(
        |token| matches!(token, TokenTree::Ident(word) if word == "transparent" || word == "fmt"),
    )
}

/// Whether someone else relies on how the type lies in memory.
/// Operation: search for a word, own call in the closure.
fn has_layout(attrs: &[syn::Attribute]) -> bool {
    const LAYOUTS: [&str; 4] = ["C", "packed", "simd", "transparent"];
    let of_repr = || arguments_of(attrs, "repr");
    let mut words = of_repr().into_iter().flatten();
    words.any(|token| matches!(token, TokenTree::Ident(word) if LAYOUTS.iter().any(|l| word == *l)))
}
