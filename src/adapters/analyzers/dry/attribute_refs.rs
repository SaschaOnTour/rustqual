//! Functions an attribute names. The macro reading it generates the call, so
//! nothing else in the source may mention them.

use syn::parse::ParseStream;
use syn::{Expr, Meta, MetaList, Token};

use super::macro_syntax::attribute_values;
use crate::adapters::shared::macro_tokens::{all_idents, idents_in_call_position};

/// What an attribute names. What its macro does with it cannot be seen, so all
/// of it is a possible use only.
#[derive(Default)]
pub(super) struct AttributeRefs {
    /// What it gives as values, serde's strings included.
    pub(super) values: Vec<Expr>,
    /// Names called in arguments that do not read as Rust: `work(.0)`; every
    /// name in those of a test case (`ARGUMENTS`).
    pub(super) called: Vec<String>,
}

/// Attributes the compiler reads itself, where every word is its own.
pub(super) const BUILT_IN: [&str; 9] = [
    "cfg", "derive", "doc", "allow", "expect", "warn", "deny", "forbid", "repr",
];

/// Attributes and options taking plain arguments, where a lone name is a value
/// and not one of the attribute's own words: `#[case(work)]`,
/// `#[case::named(work)]`, `#[arg(value_parser(work))]`.
const ARGUMENTS: [&str; 5] = ["case", "test_case", "values", "with", "value_parser"];

/// What an attribute, or one a `cfg_attr` adds, names.
/// Operation: attribute kind dispatch, own calls in closures.
pub(super) fn attribute_refs(meta: &Meta) -> AttributeRefs {
    let Meta::List(list) = meta else {
        return AttributeRefs::default();
    };
    let first = list.path.segments.first().map(|segment| &segment.ident);
    let is_one_of = |names: &[&str]| first.is_some_and(|f| names.iter().any(|name| f == name));
    let serde = || AttributeRefs {
        values: serde_functions(list),
        called: Vec::new(),
    };
    // The arguments of a test case are its own little language
    // (`1 => using check`): every name in them may be a function it runs.
    let takes_arguments = is_one_of(&ARGUMENTS);
    let called = || match takes_arguments {
        true => all_idents(&list.tokens).collect(),
        false => idents_in_call_position(&list.tokens).collect(),
    };
    let other = || AttributeRefs {
        values: attribute_values(&list.tokens, takes_arguments, &ARGUMENTS),
        called: called(),
    };
    if is_one_of(&["serde"]) {
        serde()
    } else if is_one_of(&BUILT_IN) {
        AttributeRefs::default()
    } else {
        other()
    }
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
