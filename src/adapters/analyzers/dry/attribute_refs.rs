//! Functions an attribute names. The macro reading it generates the call, so
//! nothing else in the source may mention them.

use syn::parse::ParseStream;
use syn::punctuated::Punctuated;
use syn::{Expr, Meta, MetaList, Token};

use super::macro_syntax::attribute_values;
use crate::adapters::shared::macro_tokens::idents_in_call_position;

/// What an attribute names. What its macro does with it cannot be seen, so all
/// of it is a possible use only.
#[derive(Default)]
pub(super) struct AttributeRefs {
    /// What it gives as values, serde's strings included.
    pub(super) values: Vec<Expr>,
    /// Names called in arguments that do not read as Rust: `work(.0)`.
    pub(super) called: Vec<String>,
}

/// Attributes the compiler reads itself, where every word is its own.
const BUILT_IN: [&str; 8] = [
    "cfg", "derive", "doc", "allow", "expect", "warn", "deny", "forbid",
];

/// Attributes taking plain arguments, where a lone name is a value and not one
/// of the attribute's own words: `#[case(work)]`, `#[case::named(work)]`.
const ARGUMENTS: [&str; 4] = ["case", "test_case", "values", "with"];

/// Read `attr`, and what a `cfg_attr` stands in for.
/// Operation: worklist over the attributes, own calls in closures.
pub(super) fn attribute_refs(attr: &syn::Attribute) -> AttributeRefs {
    let behind_cfg = |list: &MetaList| {
        let metas = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated);
        metas.into_iter().flatten().skip(1)
    };
    let named_by_serde = |list: &MetaList| serde_functions(list);
    let is_one_of = |names: &[&str], list: &MetaList| {
        let first = list.path.segments.first();
        first.is_some_and(|segment| names.iter().any(|name| segment.ident == name))
    };
    let given = |list: &MetaList| attribute_values(&list.tokens, is_one_of(&ARGUMENTS, list));
    let called = |list: &MetaList| idents_in_call_position(&list.tokens);
    let mut refs = AttributeRefs::default();
    let mut metas = vec![attr.meta.clone()];
    while let Some(meta) = metas.pop() {
        let Meta::List(list) = meta else {
            continue;
        };
        if list.path.is_ident("cfg_attr") {
            metas.extend(behind_cfg(&list));
        } else if list.path.is_ident("serde") {
            refs.values.extend(named_by_serde(&list));
        } else if !is_one_of(&BUILT_IN, &list) {
            refs.values.extend(given(&list));
            refs.called.extend(called(&list));
        }
    }
    refs
}

/// The functions named by the keys of one `#[serde(…)]`.
/// Operation: key dispatch, own call in the closure.
fn serde_functions(list: &MetaList) -> Vec<Expr> {
    let skip = |input: ParseStream<'_>| skip_value(input);
    let mut functions = Vec::new();
    // What follows a key serde itself would reject is of no interest.
    let _ = list.parse_nested_meta(|meta| {
        let key = meta.path.get_ident().map(|key| key.to_string());
        let suffixes: &[&str] = match key.as_deref() {
            Some(
                "default"
                | "deserialize_with"
                | "serialize_with"
                | "skip_serializing_if"
                | "getter",
            ) => &[""],
            Some("with") => &["::serialize", "::deserialize"],
            _ => return skip(meta.input),
        };
        if meta.input.peek(Token![=]) {
            let path = meta.value()?.parse::<syn::LitStr>()?.value();
            let named = suffixes.iter().map(|suffix| format!("{path}{suffix}"));
            functions.extend(named.flat_map(|function| syn::parse_str::<Expr>(&function)));
        }
        Ok(())
    });
    functions
}

/// Step over the rest of a key: `= "…"`, `(serialize = "…")`.
/// Operation: token loop, no own calls.
fn skip_value(input: ParseStream<'_>) -> syn::Result<()> {
    while !input.is_empty() && !input.peek(Token![,]) {
        input.parse::<proc_macro2::TokenTree>()?;
    }
    Ok(())
}
