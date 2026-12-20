//! What a macro may do with the names it gets. The index has one meaning for each
//! of them, but the macro may use a name several times, in different places.

use std::collections::HashSet;

use proc_macro2::{Delimiter, Ident, TokenStream, TokenTree};

use super::scopes::Locals;
use crate::adapters::analyzers::dry::macro_input::STD_MACROS;

/// Who reads the names in a macro invocation, by how much it may do with them.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Reader {
    /// Rust itself, or a macro of the standard library: one meaning each.
    Rust,
    /// Another crate's. It may build new code around a bare name, but seldom
    /// takes an expression for more than one.
    Macro,
    /// The workspace's. `each!(x.len())` may be read for several types of `x`.
    /// So may what an attribute gets.
    OwnMacro,
}

/// Macros of other crates that write out what they get several times: `either`,
/// `duplicate`.
const REPEATING: [&str; 5] = [
    "duplicate",
    "duplicate_item",
    "for_both",
    "try_left",
    "try_right",
];

/// Whether an item is written out several times.
/// Operation: filter over the attributes, no own calls.
pub(super) fn is_repeated(attrs: &[syn::Attribute]) -> bool {
    let mut names = attrs.iter().filter_map(|a| a.path().segments.last());
    names.any(|name| REPEATING.iter().any(|known| name.ident == known))
}

impl Reader {
    /// Operation: two lookups, no own calls.
    pub(super) fn of_macro(name: &str, own_macros: &HashSet<String>) -> Self {
        if own_macros.contains(name) || REPEATING.contains(&name) {
            Self::OwnMacro
        } else if STD_MACROS.contains(&name) {
            Self::Rust
        } else {
            Self::Macro
        }
    }
}

/// The names in `tokens`, and whether each may mean several things. `locals` are
/// those of the function around.
/// Operation: token walk, own calls in closures.
pub(super) fn names_for(
    tokens: &TokenStream,
    by: Reader,
    own_macros: &HashSet<String>,
    locals: &Locals,
) -> Vec<(Ident, bool)> {
    let reader_of = |tokens: &[TokenTree], at| {
        let name = macro_before(tokens, at);
        name.map_or(Reader::Rust, |name| Reader::of_macro(&name, own_macros))
    };
    let is_local = |name: &Ident| locals.are_behind(name);
    let varies = |tokens: &[TokenTree], at, by| may_vary(tokens, at, by);
    let is_alone = |tokens: &[TokenTree], at| stands_alone(tokens, at);
    let mut open = vec![(tokens.clone(), Delimiter::None, by)];
    let mut found = Vec::new();
    while let Some((tokens, delimiter, by)) = open.pop() {
        let tokens: Vec<TokenTree> = tokens.into_iter().collect();
        for (at, token) in tokens.iter().enumerate() {
            match token {
                TokenTree::Ident(name) => {
                    let is_field = delimiter == Delimiter::Brace && is_alone(&tokens, at);
                    let is_open = is_field && !is_local(name);
                    found.push((name.clone(), is_open || varies(&tokens, at, by)));
                }
                TokenTree::Group(group) => {
                    let by = by.max(reader_of(&tokens, at));
                    open.push((group.stream(), group.delimiter(), by));
                }
                _ => {}
            }
        }
    }
    found
}

/// The macro that gets the group at `at`.
/// Operation: two tokens back, no own calls.
pub(super) fn macro_before(tokens: &[TokenTree], at: usize) -> Option<String> {
    let before = |n: usize| at.checked_sub(n).and_then(|at| tokens.get(at));
    match (before(2)?, before(1)?) {
        (TokenTree::Ident(name), TokenTree::Punct(bang)) if bang.as_char() == '!' => {
            Some(name.to_string())
        }
        _ => None,
    }
}

/// Whether `fn` and the name at `at` are a signature without a body. A macro that
/// gets one may call what has that name.
/// Operation: search, no own calls.
pub(super) fn is_signature(tokens: &[TokenTree], at: usize) -> bool {
    let is_fn = at.checked_sub(1).map(|before| &tokens[before]);
    let is_fn = matches!(is_fn, Some(TokenTree::Ident(word)) if word == "fn");
    let is_body = |token: &TokenTree| matches!(token, TokenTree::Group(g) if g.delimiter() == Delimiter::Brace);
    let is_end = |token: &TokenTree| matches!(token, TokenTree::Punct(p) if p.as_char() == ';');
    let end = tokens[at..].iter().find(|t| is_body(t) || is_end(t));
    is_fn && end.is_some_and(is_end)
}

/// Whether the group at `at` is that of a `trait` or an `extern` block, which
/// declares its signatures.
/// Operation: search back to the item before, no own calls.
pub(super) fn is_declaring_block(tokens: &[TokenTree], at: usize) -> bool {
    let is_end = |token: &TokenTree| match token {
        TokenTree::Group(group) => group.delimiter() == Delimiter::Brace,
        TokenTree::Punct(punct) => punct.as_char() == ';',
        _ => false,
    };
    let header = tokens[..at].iter().rev().take_while(|token| !is_end(token));
    let mut words = header.filter(|token| matches!(token, TokenTree::Ident(_)));
    words.any(|word| ["trait", "extern"].contains(&word.to_string().as_str()))
}

/// Whether the name at `at` may mean several things to its reader.
/// Operation: two tokens back, no own calls.
fn may_vary(tokens: &[TokenTree], at: usize, by: Reader) -> bool {
    let is = |back: usize, c| {
        let token = at.checked_sub(back).and_then(|at| tokens.get(at));
        matches!(token, Some(TokenTree::Punct(p)) if p.as_char() == c)
    };
    let is_member = is(1, '.') || (is(1, ':') && is(2, ':'));
    by == Reader::OwnMacro || (by == Reader::Macro && !is_member)
}

/// Whether a token in braces has nothing but commas beside it, as a field in
/// shorthand.
/// Operation: one token either way, no own calls.
fn stands_alone(tokens: &[TokenTree], at: usize) -> bool {
    let is_comma = |t: &TokenTree| matches!(t, TokenTree::Punct(p) if p.as_char() == ',');
    let before = at.checked_sub(1).map(|at| &tokens[at]);
    before.is_none_or(is_comma) && tokens.get(at + 1).is_none_or(is_comma)
}
