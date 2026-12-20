//! What a name can mean by the way it is written: `.len()` is a method, `{len}`
//! in a text a value, `Shape::len` a member of `Shape`. Where the index has no
//! answer, this rules out most of what only shares the name.

use proc_macro2::{Spacing, TokenStream, TokenTree};

use super::aliases::Aliases;

/// How a name is written.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Form {
    /// `len`, or `module::len`.
    Free,
    /// `x.len`
    Member,
    /// `Shape::len`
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
/// Operation: match on the tokens in front, own calls in closures.
pub(super) fn form_at(tokens: &[TokenTree], at: usize, alone: Form) -> Form {
    const DECLARING: [&str; 9] = [
        "const", "enum", "fn", "let", "mod", "static", "struct", "trait", "type",
    ];
    let declares = |word: &proc_macro2::Ident| DECLARING.iter().any(|known| word == known);
    // `let Pair(a, b)` and `let Shape::Circle`.
    let is_pattern = matches!(tokens.get(at + 1), Some(TokenTree::Group(_)))
        || matches!(tokens.get(at + 1), Some(TokenTree::Punct(p)) if p.as_char() == ':' && p.spacing() == Spacing::Joint);
    let is = |token: &TokenTree, c| matches!(token, TokenTree::Punct(p) if p.as_char() == c);
    let member_of = |around: &[TokenTree]| member_of(around);
    match &tokens[..at] {
        // `*const T` and `&'static T`.
        [.., mark, TokenTree::Ident(_)] if is(mark, '*') || is(mark, '\'') => alone,
        [.., TokenTree::Ident(word)] if word == "let" && is_pattern => alone,
        [.., TokenTree::Ident(word)] if declares(word) => Form::Declared,
        [.., range, dot] if is(range, '.') && is(dot, '.') => alone,
        [.., dot] if is(dot, '.') => Form::Member,
        [around @ .., a, b] if is(a, ':') && is(b, ':') => member_of(around),
        _ => alone,
    }
}

/// A name behind `around` and `::`. What a macro's `$t` is, or `<T as Trait>`,
/// cannot be told. `<[T]>` is a slice.
/// Operation: pattern match, own calls in closures.
fn member_of(around: &[TokenTree]) -> Form {
    let is = |token: &TokenTree, c| matches!(token, TokenTree::Punct(p) if p.as_char() == c);
    let of = |name: &proc_macro2::Ident| of(&name.to_string());
    let around = match around {
        [open, inside, close] if is(open, '<') && is(close, '>') => std::slice::from_ref(inside),
        [.., close] if is(close, '>') => before_generics(around),
        _ => around,
    };
    match around {
        [.., dollar, TokenTree::Ident(_)] if is(dollar, '$') => Form::Any,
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

/// A name behind `around::`. Types begin with a capital letter, modules do not.
/// Operation: two tests, own call in the closure.
fn of(around: &str) -> Form {
    let is_type = || is_type_name(around);
    if around == "Self" {
        Form::Any
    } else if is_type() {
        Form::Of(around.to_string())
    } else {
        Form::Free
    }
}

/// Whether a name is written like that of a type: `Shape`, `__Shape`.
/// Trivial: one test.
pub(super) fn is_type_name(name: &str) -> bool {
    name.trim_start_matches('_').starts_with(char::is_uppercase)
}

/// Whether a name written like this can mean the symbol.
/// Operation: one match, own call hidden in it.
pub(super) fn can_mean(form: &Form, symbol: &str, aliases: &Aliases) -> bool {
    let is_value = symbol.ends_with('.') && !symbol.ends_with(").");
    let may_be = |around, owner| aliases.may_stand_for(around, owner);
    let symbol = symbol.replace("`r#", "`");
    match (form, owner_of(&symbol)) {
        (Form::Any, _) => true,
        (Form::Declared, _) => false,
        (Form::Placeholder, owner) => is_value && owner.is_none(),
        (Form::Free, owner) => owner.is_none(),
        (Form::Member, owner) => owner.is_some(),
        (Form::Of(_), Some(UNRESOLVED)) => true,
        (Form::Of(around), owner) => owner == Some(around) || may_be(around, owner),
    }
}

/// The type of an `impl` block rust-analyzer cannot tell, such as one a macro
/// declares: `impl#[_]new().`
const UNRESOLVED: &str = "_";

/// The type a function or a constant belongs to: `Shape` in
/// `lib/impl#[Shape]len().` and in `lib/Shape#len().`
/// Operation: cut off the name, no own calls.
fn owner_of(symbol: &str) -> Option<&str> {
    let member = symbol.trim_end_matches(['#', '.', '(', ')', '`']);
    let around = &member[..member.rfind(['#', ']', '/'])? + 1];
    if around.ends_with('/') {
        return None;
    }
    let is_of_name = |c: char| c.is_alphanumeric() || c == '_';
    let start = around.find("impl#[").map(|at| at + "impl#[".len());
    let start = start.or_else(|| around.rfind('/').map(|at| at + 1))?;
    let name = around[start..].trim_start_matches(|c| !is_of_name(c));
    let end = name.find(|c| !is_of_name(c)).unwrap_or(name.len());
    Some(&name[..end])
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
                TokenTree::Ident(name) => found.push((name.to_string(), form(&tokens, at))),
                TokenTree::Group(group) => open.push(group.stream()),
                _ => {}
            }
        }
    }
    found
}
