//! What stands in front of `::`.

use proc_macro2::{Ident, TokenTree};
use quote::ToTokens;

use super::forms::Form;

/// A name behind `around` and `::`. What a macro's `$t` is, or `<T as Trait>`,
/// cannot be told. `<[T]>` is a slice.
/// Operation: pattern match, own calls in closures.
pub(super) fn member_of(around: &[TokenTree]) -> Form {
    let is = |token: &TokenTree, c| matches!(token, TokenTree::Punct(p) if p.as_char() == c);
    let of = |name: &proc_macro2::Ident| of(&name.to_string());
    let is_generic = matches!(around, [.., close] if is(close, '>'));
    let is_keyword = |word: &Ident| syn::parse2::<Ident>(word.to_token_stream()).is_err();
    let around = match around {
        [open, inside, close] if is(open, '<') && is(close, '>') => std::slice::from_ref(inside),
        [.., close] if is(close, '>') => before_generics(around),
        _ => around,
    };
    match around {
        [.., dollar, TokenTree::Ident(name)] if is(dollar, '$') && name != "crate" => Form::Any,
        // `match <$t>::len()`
        [.., TokenTree::Ident(word)] if is_generic && is_keyword(word) => Form::Any,
        [.., TokenTree::Ident(name)] => of(name),
        [TokenTree::Group(slice)] => Form::Of(slice.to_string()),
        _ => Form::Any,
    }
}

/// What stands before the `<…>` or `::<…>` at the end.
/// Operation: search for the bracket that opens it, no own calls.
fn before_generics(tokens: &[TokenTree]) -> &[TokenTree] {
    let mut open = 0;
    let start = tokens.iter().rposition(|token| {
        match token {
            TokenTree::Punct(p) if p.as_char() == '>' => open += 1,
            TokenTree::Punct(p) if p.as_char() == '<' => open -= 1,
            _ => {}
        }
        open == 0
    });
    let before = &tokens[..start.unwrap_or_default()];
    let is_colon = |token: &TokenTree| matches!(token, TokenTree::Punct(p) if p.as_char() == ':');
    match before {
        [before @ .., a, b] if is_colon(a) && is_colon(b) => before,
        _ => before,
    }
}

/// How the last name of a path is written.
/// Operation: one match, own call in the closure.
pub(super) fn form_of_path(path: &syn::Path) -> Form {
    let of = |around: &syn::PathSegment| of(&around.ident.to_string());
    let around = path.segments.iter().rev().nth(1);
    around.map_or(Form::Free, of)
}

/// A name behind `around::`.
/// Operation: two tests, no own calls.
fn of(around: &str) -> Form {
    if around == "Self" {
        Form::Any
    } else if ["crate", "self", "super"].contains(&around) {
        Form::Free
    } else {
        Form::Of(around.trim_start_matches("r#").to_string())
    }
}
