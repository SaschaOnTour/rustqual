//! Functions an attribute names. The macro reading it generates the call, so
//! nothing else in the source may mention them.

use proc_macro2::{TokenStream, TokenTree};
use syn::ext::IdentExt;
use syn::parse::ParseStream;
use syn::{Expr, Meta, MetaList, Token};

use super::macro_syntax::attribute_values;
use crate::adapters::shared::macro_expansion::strategies;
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
const ARGUMENTS: [&str; 6] = [
    "case",
    "test_case",
    "test_matrix",
    "values",
    "with",
    "value_parser",
];

/// What an attribute, or one a `cfg_attr` adds, names.
/// Operation: attribute kind dispatch, own calls in closures.
pub(super) fn attribute_refs(meta: &Meta) -> AttributeRefs {
    let Meta::List(list) = meta else {
        return AttributeRefs::default();
    };
    let first = list.path.segments.first().map(|segment| &segment.ident);
    let is_one_of = |names: &[&str]| first.is_some_and(|f| names.iter().any(|name| f == name));
    let serde = || AttributeRefs {
        values: string_functions(list, Suffixes::Serde),
        called: Vec::new(),
    };
    // The arguments of a test case are its own little language
    // (`1 => using check`): every name in them may be a function it runs.
    let takes_arguments = is_one_of(&ARGUMENTS);
    let called = || -> Vec<String> {
        match takes_arguments {
            true => all_idents(&list.tokens).collect(),
            false => idents_in_call_position(&list.tokens).collect(),
        }
    };
    let other = || {
        let mut values = attribute_values(&list.tokens, takes_arguments, &ARGUMENTS);
        values.extend(string_functions(list, Suffixes::Other));
        let mut called = called();
        called.extend(qualified_names(&list.tokens));
        AttributeRefs { values, called }
    };
    if let Some(values) = strategies(meta) {
        // What a test macro draws from is plain Rust it runs, beside what
        // the tokens give as for any attribute: a parameter that does not
        // parse, a type a parameter names (`xs: Map`).
        let mut refs = other();
        refs.values.extend(values);
        refs
    } else if is_one_of(&["serde"]) {
        serde()
    } else if is_one_of(&BUILT_IN) {
        AttributeRefs::default()
    } else {
        other()
    }
}

/// What `with = "m"` names: serde a module holding both halves, another
/// derive (darling) the function itself, or a module like serde's.
#[derive(Clone, Copy)]
enum Suffixes {
    Serde,
    Other,
}

/// The functions the strings of one attribute name. serde's keys (`default`,
/// `with`, `…_with`, `getter`, `skip_serializing_if`) take a function, and
/// borsh, darling, der, schemars and proptest-derive follow it in the first
/// three; in any other
/// key a string that calls something or names it by a path does
/// (`strategy = "arb()"`). A lone word under another key is a name of some
/// other kind (`rename = "work"`).
/// Operation: key dispatch, own calls in closures.
fn string_functions(list: &MetaList, suffixes: Suffixes) -> Vec<Expr> {
    let skip = |input: ParseStream<'_>| skip_value(input);
    let named_by_a_key = |key: &str| {
        let with = match suffixes {
            Suffixes::Serde => &["::serialize", "::deserialize"][..],
            Suffixes::Other => &["", "::serialize", "::deserialize"][..],
        };
        let by_serde = matches!(suffixes, Suffixes::Serde);
        match key {
            "with" => Some(with),
            "default" => Some(&[""][..]),
            // serde's own; `getter = "state"` is a JavaScript name to
            // wasm_bindgen.
            "getter" | "skip_serializing_if" if by_serde => Some(&[""][..]),
            _ if key.ends_with("_with") || key.contains("_with_") => Some(&[""][..]),
            _ => None,
        }
    };
    let mut functions = Vec::new();
    // What follows a key the attribute itself would reject is of no interest.
    let _ = list.parse_nested_meta(|meta| {
        let key = meta.path.get_ident().map(|key| key.to_string());
        let by_key = key.as_deref().and_then(named_by_a_key);
        if !meta.input.peek(Token![=]) {
            return skip(meta.input);
        }
        let Ok(text) = meta.value()?.parse::<syn::LitStr>() else {
            return skip(meta.input);
        };
        let text = text.value();
        match by_key {
            Some(suffixes) => {
                let named = suffixes.iter().map(|suffix| format!("{text}{suffix}"));
                functions.extend(named.flat_map(|function| syn::parse_str::<Expr>(&function)));
            }
            None if matches!(suffixes, Suffixes::Other) => {
                let expr = syn::parse_str::<Expr>(&text).ok();
                functions.extend(expr.filter(names_by_itself));
            }
            None => {}
        }
        Ok(())
    });
    functions
}

/// Whether a string's expression names a function without a key saying so:
/// it calls something, or it is a path of more than one segment.
/// Operation: shape match, no own calls.
fn names_by_itself(expr: &Expr) -> bool {
    match expr {
        Expr::Call(_) | Expr::MethodCall(_) => true,
        Expr::Path(path) => path.path.segments.len() > 1,
        _ => false,
    }
}

/// The last segment of every path written with `::` among tokens that need
/// not read as Rust (`formats = { "email" => crate::work }`).
/// Operation: token scan over a stack, no own calls.
fn qualified_names(tokens: &TokenStream) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![tokens.clone()];
    while let Some(stream) = stack.pop() {
        let trees: Vec<TokenTree> = stream.into_iter().collect();
        for (i, tree) in trees.iter().enumerate() {
            match tree {
                TokenTree::Group(group) => stack.push(group.stream()),
                TokenTree::Ident(ident) if i >= 2 && is_path_separator(&trees[i - 2..i]) => {
                    out.push(ident.unraw().to_string());
                }
                _ => {}
            }
        }
    }
    out
}

/// Whether two tokens are `::`.
/// Operation: token predicate, no own calls.
fn is_path_separator(pair: &[TokenTree]) -> bool {
    pair.iter()
        .all(|tree| matches!(tree, TokenTree::Punct(p) if p.as_char() == ':'))
}

/// Step over the rest of a key: `= "…"`, `(serialize = "…")`.
/// Operation: token loop, no own calls.
fn skip_value(input: ParseStream<'_>) -> syn::Result<()> {
    while !input.is_empty() && !input.peek(Token![,]) {
        input.parse::<proc_macro2::TokenTree>()?;
    }
    Ok(())
}
