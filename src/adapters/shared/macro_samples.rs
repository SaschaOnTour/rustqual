//! A `macro_rules!` body as an invocation might write it out, for reading as
//! ordinary Rust.
//!
//! Not an expansion: no argument is looked at. Each metavariable becomes a
//! placeholder of its kind and each repetition stands there once, so that what
//! the body itself declares, binds and calls can be told apart — around a bare
//! `$x` nothing parses, and then a `let` is lost and a local reads as a
//! function.

use std::iter::Peekable;

use proc_macro2::{token_stream, Delimiter, Group, Ident, Punct, Spacing, Span};
use proc_macro2::{TokenStream, TokenTree};

use super::fragment_match::{Fragments, SUBSTITUTE};
use super::macro_params::{rules_of, PARAMETER_TOKENS};

/// One sample per rule of the definition.
/// Operation: one mapped collection, own calls in the closure.
pub(crate) fn sample_expansions(definition: &TokenStream) -> Vec<TokenStream> {
    let sample = |body: TokenStream, kinds: Fragments| sample_of(body, &kinds);
    let rules = rules_of(definition).into_iter();
    rules
        .map(|rule| sample(rule.transcriber, kinds_in(rule.matcher)))
        .collect()
}

/// The kind of every metavariable a matcher binds, at whatever depth.
/// Operation: scan for `$name : kind` over the groups, no own calls.
fn kinds_in(matcher: TokenStream) -> Fragments {
    let mut kinds = Fragments::new();
    let mut groups = vec![matcher];
    while let Some(group) = groups.pop() {
        let trees: Vec<TokenTree> = group.into_iter().collect();
        for window in trees.windows(PARAMETER_TOKENS) {
            if let [TokenTree::Punct(dollar), TokenTree::Ident(name), TokenTree::Punct(colon), TokenTree::Ident(kind)] =
                window
            {
                if dollar.as_char() == '$' && colon.as_char() == ':' {
                    kinds.insert(name.to_string(), kind.to_string());
                }
            }
        }
        groups.extend(trees.into_iter().filter_map(|tree| match tree {
            TokenTree::Group(inner) => Some(inner.stream()),
            _ => None,
        }));
    }
    kinds
}

/// The tokens with every `$` resolved.
/// Operation: one pass, own calls in closures.
// qual:recursive
fn sample_of(body: TokenStream, kinds: &Fragments) -> TokenStream {
    let placeholder = |name: &Ident| placeholder_of(name, kinds);
    let skip = |trees: &mut Peekable<token_stream::IntoIter>| skip_repetition_marks(trees);
    let mut out = TokenStream::new();
    let mut trees = body.into_iter().peekable();
    while let Some(tree) = trees.next() {
        let is_dollar = matches!(&tree, TokenTree::Punct(p) if p.as_char() == '$');
        match (tree, is_dollar.then(|| trees.peek().cloned()).flatten()) {
            (_, Some(TokenTree::Ident(name))) => {
                trees.next();
                out.extend(placeholder(&name));
            }
            (_, Some(TokenTree::Group(repeated))) => {
                trees.next();
                out.extend(sample_of(repeated.stream(), kinds));
                skip(&mut trees);
            }
            (TokenTree::Group(group), _) => {
                let inner = sample_of(group.stream(), kinds);
                out.extend([TokenTree::from(Group::new(group.delimiter(), inner))]);
            }
            (other, _) => out.extend([other]),
        }
    }
    out
}

/// Step over the `,` and the `*` behind `$( … ),*`, or the `&&` and the `*`.
/// Operation: tokens consumed up to the operator, no own calls.
fn skip_repetition_marks(trees: &mut Peekable<token_stream::IntoIter>) {
    let is_operator =
        |tree: &TokenTree| matches!(tree, TokenTree::Punct(p) if "*+?".contains(p.as_char()));
    /// No separator has more than two marks, and the operator is one.
    const MOST_MARKS: usize = 3;
    let _ = trees.by_ref().take(MOST_MARKS).find(is_operator);
}

/// What stands for a metavariable: nothing for a kind that may be empty or is
/// a whole item, an identifier for one that can be a name.
/// Operation: kind dispatch, no own calls.
fn placeholder_of(name: &Ident, kinds: &Fragments) -> TokenStream {
    let here = Span::call_site();
    let name = name.to_string();
    if name == "crate" {
        return TokenTree::from(Ident::new("crate", here)).into();
    }
    let ident = TokenTree::from(Ident::new(SUBSTITUTE, here));
    match kinds.get(&name).map(String::as_str) {
        Some("vis" | "item") => TokenStream::new(),
        Some("block") => TokenTree::from(Group::new(Delimiter::Brace, TokenStream::new())).into(),
        Some("lifetime") => [TokenTree::from(Punct::new('\'', Spacing::Joint)), ident]
            .into_iter()
            .collect(),
        _ => ident.into(),
    }
}
