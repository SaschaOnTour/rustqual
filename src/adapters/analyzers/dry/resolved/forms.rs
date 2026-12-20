//! How a name is written: `.len()` is a method, `{len}` in a text a value,
//! `Shape::len` a member of `Shape`. Where the index has no answer, this rules
//! out most of what only shares the name.

use proc_macro2::{TokenStream, TokenTree};

use super::paths::member_of;
use crate::adapters::shared::text_names::placeholder_names;

/// How a name is written.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Form {
    /// `len`, or `crate::len`.
    Free,
    /// `len` in `len::new`: a type or a module.
    Around,
    /// `x.len`
    Member,
    /// `Shape::len`, or `module::len`.
    Of(String),
    /// `{len}` in a text.
    Placeholder,
    /// `fn len`, or a word of an attribute's own. Names nothing that is there.
    Declared,
    /// Handed to a macro of the workspace, or a member of what cannot be told:
    /// `$t::len`.
    Any,
}

/// How the name at `at` is written. `alone` is for one with nothing in front.
/// Operation: one test more for what is free, own call in the closure.
pub(super) fn form_at(tokens: &[TokenTree], at: usize, alone: Form) -> Form {
    let form = || form_behind(tokens, at, alone);
    let is_colon = |token: &TokenTree| matches!(token, TokenTree::Punct(p) if p.as_char() == ':');
    let is_around =
        matches!(&tokens[at + 1..], [a, b, TokenTree::Ident(_), ..] if is_colon(a) && is_colon(b));
    match form() {
        Form::Free if is_around => Form::Around,
        form => form,
    }
}

/// How it is written by what stands in front.
/// Operation: match on the tokens in front, own calls in closures.
fn form_behind(tokens: &[TokenTree], at: usize, alone: Form) -> Form {
    const DECLARING: [&str; 9] = [
        "const", "enum", "fn", "let", "mod", "static", "struct", "trait", "type",
    ];
    let declares = |word: &proc_macro2::Ident| DECLARING.iter().any(|known| word == known);
    // `let Pair(a, b)`, `let Shape::Circle` and `if let LIMIT = n`.
    let is_pattern =
        || matches!(&tokens[at], TokenTree::Ident(name) if is_type_name(&name.to_string()));
    let is = |token: &TokenTree, c| matches!(token, TokenTree::Punct(p) if p.as_char() == c);
    let member_of = |around: &[TokenTree]| member_of(around);
    match &tokens[..at] {
        // `*const T` and `&'static T`.
        [.., mark, TokenTree::Ident(_)] if is(mark, '*') || is(mark, '\'') => alone,
        [.., TokenTree::Ident(word)] if word == "let" && is_pattern() => alone,
        [.., TokenTree::Ident(word)] if declares(word) => Form::Declared,
        [.., range, dot] if is(range, '.') && is(dot, '.') => alone,
        [.., dot] if is(dot, '.') => Form::Member,
        [around @ .., a, b] if is(a, ':') && is(b, ':') => member_of(around),
        _ => alone,
    }
}

/// Whether a name is written like that of a type: `Shape`, `__Shape`.
/// Trivial: one test.
pub(super) fn is_type_name(name: &str) -> bool {
    name.trim_start_matches('_').starts_with(char::is_uppercase)
}

/// The names in `tokens` and how each is written, where the tokens are Rust that
/// stands in a text.
/// Operation: walk over the groups, own call in the closure.
pub(super) fn forms_in(tokens: TokenStream) -> Vec<(String, Form)> {
    let form = |tokens: &[TokenTree], at| form_at(tokens, at, Form::Free);
    let mut open = vec![tokens];
    let mut found = Vec::new();
    while let Some(tokens) = open.pop() {
        let tokens: Vec<TokenTree> = tokens.into_iter().collect();
        for (at, token) in tokens.iter().enumerate() {
            match token {
                TokenTree::Ident(name) => {
                    let name = name.to_string().trim_start_matches("r#").to_string();
                    found.push((name, form(&tokens, at)));
                }
                TokenTree::Literal(text) => {
                    let shown = placeholder_names(&text.to_string()).into_iter();
                    found.extend(shown.map(|name| (name, Form::Placeholder)));
                }
                TokenTree::Group(group) => open.push(group.stream()),
                _ => {}
            }
        }
    }
    found
}
