//! Names of fields in tokens that do not read as Rust.

use std::collections::HashSet;

use proc_macro2::{Delimiter, Ident, TokenStream, TokenTree};

use super::comparisons::COMPARING_MACROS;
use super::macro_input::is_own;
use super::macro_reach::MacroBodies;

/// The workspace's macros, and what they do with a value they are given.
#[derive(Default)]
pub(super) struct ValueMacros {
    pub(super) names: HashSet<String>,
    /// Those that take a pattern, `$p:pat`.
    pub(super) taking_patterns: HashSet<String>,
    /// Those that compare an argument.
    pub(super) comparing: HashSet<String>,
}

/// What an invocation does with what it is given.
pub(super) struct OwnUse {
    pub(super) is_own: bool,
    /// Whether a lone name may be that of a field.
    pub(super) names_fields: bool,
    pub(super) takes_pattern: bool,
    pub(super) compares: bool,
}

impl ValueMacros {
    /// Operation: lookups, own call in the closure.
    pub(super) fn use_of(&self, path: &syn::Path) -> OwnUse {
        let is_own = || is_own(path, &self.names);
        let name = path.segments.last().filter(|_| is_own());
        let is_offset_of = || path.segments.last().is_some_and(|s| s.ident == "offset_of");
        let name = name.map(|segment| segment.ident.to_string());
        let is_in = |these: &HashSet<String>| name.as_ref().is_some_and(|n| these.contains(n));
        OwnUse {
            is_own: name.is_some(),
            names_fields: name.is_some() || is_offset_of(),
            takes_pattern: is_in(&self.taking_patterns),
            compares: is_in(&self.comparing),
        }
    }

    /// Operation: filters over the definitions, own calls in closures.
    pub(super) fn of(bodies: MacroBodies) -> Self {
        let those = |does: &dyn Fn(&[TokenTree]) -> bool| {
            let does =
                |definitions: &Vec<TokenStream>| definitions.iter().any(|d| any_level(d, does));
            let found = bodies.iter().filter(|(_, definitions)| does(definitions));
            found.map(|(name, _)| name.clone()).collect()
        };
        Self {
            taking_patterns: those(&|tokens| takes_pattern(tokens)),
            comparing: those(&|tokens| compares_argument(tokens)),
            names: bodies.keys().cloned().collect(),
        }
    }
}

/// Whether `is_so` holds for the tokens, or for those in one of their groups.
/// Operation: token walk, no own calls.
fn any_level(tokens: &TokenStream, is_so: &dyn Fn(&[TokenTree]) -> bool) -> bool {
    let mut open = vec![tokens.clone()];
    while let Some(tokens) = open.pop() {
        let tokens: Vec<TokenTree> = tokens.into_iter().collect();
        if is_so(&tokens) {
            return true;
        }
        let groups = tokens.iter().filter_map(|token| match token {
            TokenTree::Group(group) => Some(group.stream()),
            _ => None,
        });
        open.extend(groups);
    }
    false
}

/// Operation: token match, no own calls.
fn takes_pattern(tokens: &[TokenTree]) -> bool {
    tokens.windows(2).any(|pair| match pair {
        [TokenTree::Punct(colon), TokenTree::Ident(kind)] => {
            colon.as_char() == ':' && (kind == "pat" || kind == "pat_param")
        }
        _ => false,
    })
}

/// `$a == …`, `… != *$b` or `assert_eq!($a, …)`.
/// Operation: token match, no own calls.
fn compares_argument(tokens: &[TokenTree]) -> bool {
    let is = |token: Option<&TokenTree>, marks: &str| matches!(token, Some(TokenTree::Punct(p)) if marks.contains(p.as_char()));
    let before = |at: usize, back: usize| at.checked_sub(back).and_then(|at| tokens.get(at));
    let holds_argument = |group: &TokenTree| match group {
        TokenTree::Group(group) => group
            .stream()
            .into_iter()
            .any(|token| is(Some(&token), "$")),
        _ => false,
    };
    (0..tokens.len()).any(|at| match &tokens[at] {
        TokenTree::Punct(_) => {
            let is_comparison = is(tokens.get(at), "=!") && is(tokens.get(at + 1), "=");
            let follows = tokens[at..]
                .iter()
                .skip(2)
                .find(|token| !is(Some(token), "&*"));
            is_comparison && (is(before(at, 2), "$") || is(follows, "$"))
        }
        TokenTree::Ident(name) => {
            COMPARING_MACROS.iter().any(|known| name == known)
                && tokens.get(at + 2).is_some_and(holds_argument)
        }
        _ => false,
    })
}

/// The groups in `tokens` that are patterns, or stand in one.
/// Operation: token walk, own call in the closure.
pub(super) fn patterns_in(tokens: &TokenStream) -> TokenStream {
    let is_pattern = |rest: &[TokenTree]| is_pattern(rest);
    let mut open = vec![tokens.clone()];
    let mut patterns = TokenStream::new();
    while let Some(tokens) = open.pop() {
        let tokens: Vec<TokenTree> = tokens.into_iter().collect();
        for (at, token) in tokens.iter().enumerate() {
            if let TokenTree::Group(group) = token {
                open.push(group.stream());
                patterns.extend(is_pattern(&tokens[at + 1..]).then(|| token.clone()));
            }
        }
    }
    patterns
}

/// Whether the name at `at` is a member and no method: `x.len`, not `x.len()`
/// or `0..len`.
/// Operation: one token either way, no own calls.
pub(super) fn is_member(tokens: &[TokenTree], at: usize) -> bool {
    let is_dot = |back: usize| {
        let token = at.checked_sub(back).and_then(|at| tokens.get(at));
        matches!(token, Some(TokenTree::Punct(p)) if p.as_char() == '.')
    };
    let is_called = matches!(tokens.get(at + 1),
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Parenthesis);
    is_dot(1) && !is_dot(2) && !is_called
}

/// Whether a group followed by `rest` is a pattern: one of an arm, a `let` or
/// a `for`.
/// Operation: token match, no own calls.
fn is_pattern(rest: &[TokenTree]) -> bool {
    let is = |token: &TokenTree, c| matches!(token, TokenTree::Punct(p) if p.as_char() == c);
    let is_arrow = |pair: &[TokenTree]| is(&pair[0], '=') && is(&pair[1], '>');
    match rest {
        [TokenTree::Ident(word), guard @ ..] => match word.to_string().as_str() {
            "if" => guard.windows(2).any(is_arrow),
            "in" => true,
            _ => false,
        },
        [bar, next, ..] if is(bar, '|') => !is(next, '|'),
        [equals, next, ..] => is(equals, '=') && !is(next, '='),
        _ => false,
    }
}

/// Whether the name at `at` is the `x` of `x: n`, and not of `$x:expr`.
/// Operation: a token either way, no own calls.
pub(super) fn is_label(tokens: &[TokenTree], at: usize) -> bool {
    let is = |at: Option<usize>, c| {
        let token = at.and_then(|at| tokens.get(at));
        matches!(token, Some(TokenTree::Punct(p)) if p.as_char() == c)
    };
    is(Some(at + 1), ':') && !is(Some(at + 2), ':') && !is(at.checked_sub(1), '$')
}

/// Whether the name at `at` is all there is between two separators: the `x` of
/// `get!(s => x)`, not that of `S { x }`.
/// Operation: a token either way, no own calls.
pub(super) fn is_alone(tokens: &[TokenTree], at: usize, around: Delimiter) -> bool {
    let is_one_of = |at: Option<usize>, marks: &str| match at.map(|at| tokens.get(at)) {
        Some(Some(TokenTree::Punct(mark))) => marks.contains(mark.as_char()),
        Some(Some(_)) => false,
        Some(None) | None => true,
    };
    around != Delimiter::Brace
        && is_one_of(at.checked_sub(1), ",;=>")
        && is_one_of(Some(at + 1), ",;=")
}

/// The names in `tokens` that are `wanted` at their place, given the bracket
/// around them.
/// Operation: token walk, no own calls.
pub(super) fn names_in(
    tokens: &TokenStream,
    wanted: impl Fn(&[TokenTree], usize, Delimiter) -> bool,
) -> Vec<Ident> {
    let mut open = vec![(tokens.clone(), Delimiter::None)];
    let mut found = Vec::new();
    while let Some((tokens, delimiter)) = open.pop() {
        let tokens: Vec<TokenTree> = tokens.into_iter().collect();
        for (at, token) in tokens.iter().enumerate() {
            match token {
                TokenTree::Ident(name) if wanted(&tokens, at, delimiter) => {
                    found.push(name.clone());
                }
                TokenTree::Group(group) => open.push((group.stream(), group.delimiter())),
                _ => {}
            }
        }
    }
    found
}

/// Whether a token in braces has nothing but commas beside it, as a field in
/// shorthand.
/// Operation: one token either way, no own calls.
pub(super) fn is_shorthand(tokens: &[TokenTree], at: usize, around: Delimiter) -> bool {
    let is_comma = |t: &TokenTree| matches!(t, TokenTree::Punct(p) if p.as_char() == ',');
    let before = at.checked_sub(1).map(|at| &tokens[at]);
    let is_alone = before.is_none_or(is_comma) && tokens.get(at + 1).is_none_or(is_comma);
    around == Delimiter::Brace && is_alone
}
