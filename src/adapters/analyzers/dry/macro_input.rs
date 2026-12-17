//! What a macro invocation receives, as syntax whose scopes can be walked.
//!
//! `macro_tokens::recover_exprs` flattens a block to its expressions, which is
//! enough to find calls. Telling a local from a function needs the `let`s and
//! the patterns too, so here a block stays a block.
//!
//! What a macro does with a bare name depends on who wrote it. The workspace's
//! own `macro_rules!` can be read, and `name_of!(work)` may only spell `work`;
//! what a macro of another crate does cannot, so there the name is taken as
//! used — `criterion_group!(benches, work)` runs it.

use std::collections::HashSet;

use proc_macro2::{Ident, TokenStream, TokenTree};
use syn::parse::{ParseStream, Parser};
use syn::punctuated::Punctuated;
use syn::Token;

use crate::adapters::shared::macro_tokens::only_quotes;

pub(super) enum MacroInput {
    /// Comma-separated expressions; `bare_counts` unless the macro may only
    /// spell an argument that is nothing but a name.
    Arguments {
        exprs: Vec<syn::Expr>,
        bare_counts: bool,
    },
    /// A body of statements: `run! { let x = 1; f(x) }`, `vec![x; 3]`.
    Block(syn::Block),
    /// `matches!(value, pattern if guard)`, as the `match` it expands to.
    Match(syn::ExprMatch),
    /// The names standing where a value would, in a macro's own syntax:
    /// `phf_map! { "a" => work }`. None where the macro only quotes.
    Names(Vec<Ident>),
}

/// Read what `node` receives; `own_macros` are those the workspace defines.
/// Operation: parser dispatch in order, own calls in closures.
pub(super) fn macro_input(node: &syn::Macro, own_macros: &HashSet<String>) -> MacroInput {
    let name = node.path.segments.last().map(|s| &s.ident);
    let named = |expected: &str| name.is_some_and(|n| n == expected);
    let quotes = || name.is_some_and(only_quotes);
    let is_own = named("macro_rules") || name.is_some_and(|n| own_macros.contains(&n.to_string()));
    let matched = || matches_input.parse2(node.tokens.clone()).ok();
    let names = || match is_own {
        true => Vec::new(),
        false => names_in_value_position(&node.tokens),
    };
    let list = Punctuated::<syn::Expr, Token![,]>::parse_terminated;
    let tokens = &node.tokens;
    if quotes() {
        MacroInput::Names(Vec::new())
    } else if let Some(matched) = named("matches").then(matched).flatten() {
        MacroInput::Match(matched)
    } else if let Ok(exprs) = list.parse2(tokens.clone()) {
        MacroInput::Arguments {
            exprs: exprs.into_iter().collect(),
            bare_counts: !is_own,
        }
    } else if let Ok(block) = syn::parse2(quote::quote! { { #tokens } }) {
        MacroInput::Block(block)
    } else {
        MacroInput::Names(names())
    }
}

/// The names standing alone between separators — `=> work,`, `: work }`,
/// `[a, work]` — at any depth. A key (`work: 1`), an element (`work { … }`), a
/// call and a field (`x.work`) are none, nor is a name the same tokens bind
/// with `for` or `let`.
/// Operation: two filters over the idents, own call hidden in a closure.
fn names_in_value_position(tokens: &TokenStream) -> Vec<Ident> {
    let idents = |tokens| idents_with_neighbours(tokens);
    let seen = idents(tokens);
    let separates = |tree: &Option<TokenTree>, set: &str| match tree {
        None => true,
        Some(TokenTree::Punct(p)) => set.contains(p.as_char()),
        Some(_) => false,
    };
    let binds = |tree: &Option<TokenTree>| matches!(tree, Some(TokenTree::Ident(k)) if k == "for" || k == "let");
    let bound: HashSet<&Ident> = seen
        .iter()
        .filter(|(before, _, _)| binds(before))
        .map(|(_, name, _)| name)
        .collect();
    seen.iter()
        .filter(|(before, _, after)| separates(before, "=>:,;&|") && separates(after, ",;|"))
        .map(|(_, name, _)| name)
        .filter(|name| !bound.contains(name))
        .cloned()
        .collect()
}

/// Every ident at any depth, with the token before and after it in its group.
/// Operation: worklist over the groups, no own calls.
fn idents_with_neighbours(
    tokens: &TokenStream,
) -> Vec<(Option<TokenTree>, Ident, Option<TokenTree>)> {
    let mut groups = vec![tokens.clone()];
    let mut seen = Vec::new();
    while let Some(group) = groups.pop() {
        let mut before = None;
        let mut trees = group.into_iter().peekable();
        while let Some(tree) = trees.next() {
            match &tree {
                TokenTree::Group(inner) => groups.push(inner.stream()),
                TokenTree::Ident(name) => seen.push((before, name.clone(), trees.peek().cloned())),
                _ => {}
            }
            before = Some(tree);
        }
    }
    seen
}

/// `value, pattern if guard` with an optional trailing comma.
/// Operation: sequential parse, no own calls.
fn matches_input(input: ParseStream<'_>) -> syn::Result<syn::ExprMatch> {
    let value: syn::Expr = input.parse()?;
    input.parse::<Token![,]>()?;
    let pattern = syn::Pat::parse_multi_with_leading_vert(input)?;
    let guard = input
        .peek(Token![if])
        .then(|| Ok::<_, syn::Error>((input.parse::<Token![if]>()?, input.parse::<syn::Expr>()?)))
        .transpose()?
        .map(|(_, condition)| quote::quote! { if #condition });
    input.parse::<Option<Token![,]>>()?;
    syn::parse2(quote::quote! { match (#value) { #pattern #guard => {} } })
}
