//! Best-effort recovery of what a macro's opaque token stream references.
//!
//! `syn`'s visitor treats a macro body as an opaque [`proc_macro2::TokenStream`],
//! so calls, identifiers, and `self` uses inside `vec![…]`, `format!(…)`,
//! `rsx!{…}` etc. are invisible to every analyzer that only walks the AST.
//! This module is the single place that re-derives that information, so the
//! call-graph / cohesion / structural sites don't each reinvent a weaker copy
//! (the historical bug: ~7 independent `Punctuated<Expr, Comma>` parses, each
//! blind to the `;`-repeat and block-bodied forms).
//!
//! Two levels, matching the two safe directions:
//! - [`recover_exprs`] — *structured*: returns real [`syn::Expr`]s, so callers
//!   can run their normal expr visitors. Safe for everyone (no false positives,
//!   only best-effort recall). The architecture `forbid_*` matchers use ONLY
//!   this — a raw over-collecting fallback there would manufacture false
//!   forbidden-call violations.
//! - [`idents_in_call_position`] — *raw, positional*: for reachability consumers
//!   (dead-code, TQ). It harvests idents in call/construction position only, so
//!   DSL prop keys and locals don't pollute the call set. Mostly an extra name
//!   only *suppresses* a finding; where one can raise it (production's calls in
//!   TQ-003 and the marker check), DRY decides per name — see `dry/macro_calls`.
//! - [`tokens_reference_ident`] — *raw, presence*: SLM's yes/no "does this body
//!   reference `self`" check.

use std::collections::HashSet;

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use syn::ext::IdentExt;

use super::text_names::placeholder_names;

/// Best-effort extraction of the expressions embedded in a macro token stream.
/// Most macros accept comma-separated exprs (`assert!(a, b)`, `format!("{}", x)`),
/// but block-like bodies (`tokio::select! { … }`) and separator-`;` variants
/// (`vec![x; n]`) don't. Three strategies in order:
/// 1. Comma-separated `syn::Expr` list (covers ~90% of macro calls).
/// 2. Brace-wrapped parse as a `syn::Block` — extracts every statement
///    expression, covering block-bodied and `;`-separated forms.
/// 3. Single `syn::Expr` — for macros whose argument is one expression.
///
/// Silent-skips (returns empty) on total parse failure (extern-DSL macros with
/// custom grammar) — recover their calls via [`idents_in_call_position`] where
/// the consumer can safely over-collect.
/// Operation: parser dispatch over fallback strategies, no own calls.
pub fn recover_exprs(tokens: &TokenStream) -> Vec<syn::Expr> {
    use syn::parse::Parser;
    use syn::punctuated::Punctuated;
    use syn::Token;
    let parser = Punctuated::<syn::Expr, Token![,]>::parse_terminated;
    if let Ok(exprs) = parser.parse2(tokens.clone()) {
        return exprs.into_iter().collect();
    }
    let braced = quote::quote! { { #tokens } };
    if let Ok(block) = syn::parse2::<syn::Block>(braced) {
        return block.stmts.into_iter().flat_map(stmt_exprs).collect();
    }
    if let Ok(expr) = syn::parse2::<syn::Expr>(tokens.clone()) {
        return vec![expr];
    }
    Vec::new()
}

/// The expressions carried by a block statement (zero or more): a bare
/// expression; a `let`'s initialiser **plus** its `else { … }` diverging block
/// (let-else), so a call reachable only through the diverging branch is not
/// dropped; or a trailing-`;` macro statement (`format!(…);`) lifted back to an
/// `Expr::Macro` so nested macro calls inside a `;`-separated body survive.
/// `Stmt::Item` (e.g. a `const X = f();` nested in a macro body) is deliberately
/// dropped — an uncommon shape; its calls are recovered by the reachability
/// consumers' positional fallback. Operation: stmt-shape match, no own calls.
fn stmt_exprs(stmt: syn::Stmt) -> Vec<syn::Expr> {
    match stmt {
        syn::Stmt::Expr(e, _) => vec![e],
        syn::Stmt::Local(l) => l
            .init
            .map(|init| {
                let mut exprs = vec![*init.expr];
                if let Some((_, diverge)) = init.diverge {
                    exprs.push(*diverge);
                }
                exprs
            })
            .unwrap_or_default(),
        syn::Stmt::Macro(m) => vec![syn::Expr::Macro(syn::ExprMacro {
            attrs: m.attrs,
            mac: m.mac,
        })],
        _ => Vec::new(),
    }
}

/// Identifiers in `tokens` that sit in *call or construction position*,
/// recursing into nested groups (order unspecified):
/// - an `Ident` followed by a `(…)` group — a call (`helper(…)`,
///   `helper::<T>(…)`), any case, but no declaration (`fn helper(…)`);
/// - an **UpperCamelCase** `Ident` followed by a `{…}` group — a struct literal
///   or DSL component render (`Component { … }`).
///
/// The UpperCamelCase gate on brace-groups is what separates a component/struct
/// render from a lowercase DSL element tag (`div { … }`, `button { … }`): a
/// lowercase tag is never a Rust function/struct, so harvesting it could only
/// mask an unused `fn div()` — excluding it keeps the over-collection tight. A
/// real lowercase function is still captured via its `(…)` call form.
///
/// This is the precise raw fallback for DSL macro bodies (`rsx!{ Component {
/// prop: x } }`) that [`recover_exprs`] cannot parse: it captures the
/// component/function reference while EXCLUDING prop keys, field names, locals,
/// type-path segments, element tags, and string contents — so a prop named like
/// a production function (`Widget { helper: "x" }`) does NOT spuriously mark
/// `helper` as called. The consumer intersects the result against known
/// function/component names. Operation: positional token-tree walk, no own calls.
pub fn idents_in_call_position(tokens: &TokenStream) -> impl Iterator<Item = String> {
    let mut out = Vec::new();
    let mut stack: Vec<TokenStream> = vec![tokens.clone()];
    while let Some(stream) = stack.pop() {
        let trees: Vec<TokenTree> = stream.into_iter().collect();
        for (i, tt) in trees.iter().enumerate() {
            match tt {
                TokenTree::Ident(id)
                    if is_call_position(id, token_after(&trees, i))
                        && !is_metavariable_at(&trees, i)
                        && !is_declared_at(&trees, i)
                        && !is_shorthand_tag_at(&trees, i) =>
                {
                    out.push(id.unraw().to_string());
                }
                TokenTree::Group(g) => stack.push(g.stream()),
                _ => {}
            }
        }
    }
    out.into_iter()
}

/// The tokens from one path segment to the next: `:`, `:`, the ident.
const PATH_STEP: usize = 3;

/// The `::` in front of a path from the root.
const LEADING_COLONS: usize = 2;

/// UpperCamelCase names right after a `<`, at the end of a path: the tag of a
/// component in markup (`html! { <Comp a=1 /> }`, `<ui::Comp />`) or a type
/// argument (`run::<Comp>()`). A lower-case name there is an element or a type
/// of the language.
/// Operation: token scan, own calls in the guard.
pub fn tag_names(tokens: &TokenStream) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack: Vec<TokenStream> = vec![tokens.clone()];
    while let Some(stream) = stack.pop() {
        let trees: Vec<TokenTree> = stream.into_iter().collect();
        let opens = |i: usize| matches!(&trees[i], TokenTree::Punct(p) if p.as_char() == '<');
        for start in (0..trees.len()).filter(|&i| opens(i)) {
            let colon =
                |i: usize| matches!(trees.get(i), Some(TokenTree::Punct(p)) if p.as_char() == ':');
            // A leading `::`: `<::app::Comp />`.
            let leading = colon(start + 1) && colon(start + 2);
            let mut at = start + 1 + LEADING_COLONS * usize::from(leading);
            while colon(at + 1) && colon(at + 2) {
                at += PATH_STEP;
            }
            match trees.get(at) {
                Some(TokenTree::Ident(id)) if is_component_name(id) => {
                    out.push(id.unraw().to_string())
                }
                _ => {}
            }
        }
        let groups = trees.into_iter().filter_map(|tt| match tt {
            TokenTree::Group(g) => Some(g.stream()),
            _ => None,
        });
        stack.extend(groups);
    }
    out
}

/// Whether `id`, given the token immediately after it, is in call/construction
/// position: a `(…)` group is a call (any case); a `{…}` group counts only when
/// `id` is UpperCamelCase (a component/struct, not a lowercase element tag).
/// Operation: delimiter + casing predicate, no own calls.
fn is_call_position(id: &proc_macro2::Ident, next: Option<&TokenTree>) -> bool {
    let Some(TokenTree::Group(g)) = next else {
        return false;
    };
    match g.delimiter() {
        Delimiter::Parenthesis => true,
        Delimiter::Brace => is_component_name(id),
        _ => false,
    }
}

/// Whether `Name { .. }` can be a component render: UpperCamelCase.
/// Operation: casing predicate, no own calls.
pub fn is_component_name(id: &proc_macro2::Ident) -> bool {
    let name = id.to_string();
    name.chars().next().is_some_and(char::is_uppercase)
}

/// The token after the name at `at`, past its generic arguments: the `(…)` of
/// `work::<Vec<u8>>(…)`.
/// Operation: bracket matching, no own calls.
fn token_after(trees: &[TokenTree], at: usize) -> Option<&TokenTree> {
    let is =
        |i: usize, c: char| matches!(trees.get(i), Some(TokenTree::Punct(p)) if p.as_char() == c);
    let mut next = at + 1;
    if is(next, ':') && is(next + 1, ':') && is(next + 2, '<') {
        next += 2;
        let mut open = 0;
        while next < trees.len() {
            // Not the `>` of `fn() -> u8`.
            let closes = is(next, '>') && !is(next - 1, '-');
            open = open + usize::from(is(next, '<')) - usize::from(closes);
            next += 1;
            if open == 0 {
                break;
            }
        }
    }
    trees.get(next)
}

/// True if `name` appears as an identifier anywhere in `tokens` (recursing into
/// groups), or as a `{…}` placeholder in a string literal. Never fails — for
/// yes/no presence checks like SLM's "does this macro body reference `self`",
/// where parsing the body as exprs is both unnecessary and fragile (e.g.
/// `matches!(self, Variant(_))` won't parse as an expr list). A spurious hit
/// only errs toward "reference present", the safe direction for a
/// self-less-method check — which is also why the placeholders count:
/// `format!("{self:?}")` is one `Literal` to `proc_macro2`, and missing it
/// reported a method that plainly uses `self` as self-less.
/// Integration: token walk + placeholder extraction.
pub fn tokens_reference_ident(tokens: &TokenStream, name: &str) -> bool {
    let mut stack: Vec<TokenStream> = vec![tokens.clone()];
    while let Some(stream) = stack.pop() {
        for tt in stream {
            match tt {
                TokenTree::Ident(id) if id == name => return true,
                TokenTree::Group(g) => stack.push(g.stream()),
                TokenTree::Literal(lit) if names_placeholder(&lit, name) => return true,
                _ => {}
            }
        }
    }
    false
}

/// Whether a literal interpolates `name`.
/// Operation: placeholder lookup, own call hidden in the closure.
fn names_placeholder(lit: &proc_macro2::Literal, name: &str) -> bool {
    placeholder_names(&lit.to_string())
        .iter()
        .any(|p| p == name)
}

/// Every identifier in `tokens`, recursing into groups and into the
/// placeholders of string literals. The raw, maximally generous harvest — no
/// position or casing filter — for the question "does anything here refer to
/// this name at all". A spurious hit only errs toward "referenced", which for a
/// dead-declaration check is the safe direction: it suppresses a finding rather
/// than inventing one. Integration: token walk + placeholder extraction.
pub fn all_idents(tokens: &TokenStream) -> impl Iterator<Item = String> {
    let mut out = Vec::new();
    let mut stack: Vec<TokenStream> = vec![tokens.clone()];
    while let Some(stream) = stack.pop() {
        let trees: Vec<TokenTree> = stream.into_iter().collect();
        for (i, tt) in trees.iter().enumerate() {
            match tt {
                TokenTree::Ident(id) if !is_metavariable_at(&trees, i) => {
                    out.push(id.unraw().to_string())
                }
                TokenTree::Group(g) => stack.push(g.stream()),
                TokenTree::Literal(lit) => out.extend(placeholder_names(&lit.to_string())),
                _ => {}
            }
        }
    }
    out.into_iter()
}

/// Whether the ident at `at` is a `macro_rules!` metavariable — `$f`, `$T`.
/// It stands for whatever an invocation passes, never for the declaration
/// that happens to share its name; reading `$f()` as a call of `fn f` hid a
/// dead function and, since TQ-003 and the marker check read the same call
/// set, reported it untested and a working `qual:api` spent.
/// Operation: one-token lookback, no own calls.
fn is_metavariable_at(trees: &[TokenTree], at: usize) -> bool {
    at.checked_sub(1)
        .and_then(|i| trees.get(i))
        .is_some_and(|tt| matches!(tt, TokenTree::Punct(p) if p.as_char() == '$'))
}

/// Whether the ident at `at` is the name in `fn name(…)`.
/// Operation: one-token lookback, no own calls.
fn is_declared_at(trees: &[TokenTree], at: usize) -> bool {
    let before = at.checked_sub(1).and_then(|i| trees.get(i));
    matches!(before, Some(TokenTree::Ident(keyword)) if keyword == "fn")
}

/// The macros invoked in the tokens, quoted ones left out: the `run` of
/// `run!(…)`.
/// Operation: positional token scan over the groups, own call in the guard.
pub fn invoked_names(tokens: &TokenStream) -> Vec<String> {
    let quoted = |trees: &[TokenTree], at: usize| is_quoted_at(trees, at);
    let mut out = Vec::new();
    let mut stack = vec![tokens.clone()];
    while let Some(stream) = stack.pop() {
        let trees: Vec<TokenTree> = stream.into_iter().collect();
        for (at, tree) in trees.iter().enumerate() {
            match (tree, trees.get(at + 1), trees.get(at + 2)) {
                (
                    TokenTree::Ident(name),
                    Some(TokenTree::Punct(bang)),
                    Some(TokenTree::Group(_)),
                ) if bang.as_char() == '!' => {
                    out.push(name.to_string());
                }
                (TokenTree::Group(group), _, _) if !quoted(&trees, at) => {
                    stack.push(group.stream());
                }
                _ => {}
            }
        }
    }
    out
}

/// Whether the name at `at` is the tag a `<` opens, a `{…}` after it: yew's
/// shorthand `<Comp {x} />` for `<Comp x={x} />`, which renders through the
/// type, not dioxus's `Comp { x }`.
/// Operation: backward scan over the path, no own calls.
fn is_shorthand_tag_at(trees: &[TokenTree], at: usize) -> bool {
    let is =
        |i: usize, c: char| matches!(trees.get(i), Some(TokenTree::Punct(p)) if p.as_char() == c);
    let braced = matches!(
        trees.get(at + 1),
        Some(TokenTree::Group(g)) if g.delimiter() == Delimiter::Brace
    );
    let mut start = at;
    while start >= LEADING_COLONS && is(start - 1, ':') && is(start - 2, ':') {
        start -= LEADING_COLONS;
        let segment = start.checked_sub(1).and_then(|i| trees.get(i));
        start -= usize::from(matches!(segment, Some(TokenTree::Ident(_))));
    }
    braced && start.checked_sub(1).is_some_and(|i| is(i, '<'))
}

/// Macros whose body is turned into tokens or text rather than run. `$f()`
/// inside one of these is not a call, and reading it as one lets the
/// invocation excuse a function nothing ever executes.
///
/// A list of names, because there is no general rule: a macro's arguments are
/// evaluated or quoted by its own definition, and rustqual does not expand. It
/// only has to be complete for the ones that quote — `quote_spanned!` was
/// missing while `quote!` was there, which is exactly how such a list rots.
const NON_EXECUTING: [&str; 5] = [
    "stringify",
    "quote",
    "quote_spanned",
    "parse_quote",
    "parse_quote_spanned",
];

/// Whether the macro only quotes its input.
/// Operation: list lookup on the last segment, no own calls.
pub fn only_quotes(invoked: &syn::Macro) -> bool {
    let name = invoked.path.segments.last().map(|s| &s.ident);
    name.is_some_and(|n| NON_EXECUTING.iter().any(|quoting| n == quoting))
}

/// Whether the macro makes text of its input, which unlike quoted tokens no
/// code can run.
/// Operation: last segment check, no own calls.
pub fn only_spells(invoked: &syn::Macro) -> bool {
    let name = invoked.path.segments.last();
    name.is_some_and(|name| name.ident == "stringify")
}

/// Whether the tree at `at` is the body of a macro that only quotes its input.
/// Operation: two-token lookback, no own calls.
pub fn is_quoted_at(trees: &[TokenTree], at: usize) -> bool {
    at >= 2
        && matches!(&trees[at - 1], TokenTree::Punct(p) if p.as_char() == '!')
        && matches!(&trees[at - 2], TokenTree::Ident(id)
            if NON_EXECUTING.contains(&id.to_string().as_str()))
}

/// The metavariable names this transcriber applies as a callee: the `f` of
/// `$f(…)`, `$f::<T>(…)` and `($f)(…)` — all the same call, and
/// looking only for the argument group right after the metavariable reported
/// a function such a macro really runs as never called. Quoting macros are
/// skipped, since `stringify!($f())` calls nothing.
/// Operation: positional token-tree scan, own call hidden in the closure.
pub fn called_metavariables(tokens: &TokenStream) -> HashSet<String> {
    let wrapped = |tt: &TokenTree| wrapped_metavariable(tt);
    let is_arguments = |tree: Option<&TokenTree>| {
        matches!(tree, Some(TokenTree::Group(g))
            if g.delimiter() == Delimiter::Parenthesis)
    };
    let is_called = |trees: &[TokenTree], at: usize| is_arguments(token_after(trees, at));
    let mut out = HashSet::new();
    let mut stack: Vec<TokenStream> = vec![tokens.clone()];
    while let Some(stream) = stack.pop() {
        let trees: Vec<TokenTree> = stream.into_iter().collect();
        for (i, tt) in trees.iter().enumerate() {
            match tt {
                TokenTree::Group(g) if !is_quoted_at(&trees, i) => stack.push(g.stream()),
                _ => {}
            }
            let is_dollar = matches!(tt, TokenTree::Punct(p) if p.as_char() == '$');
            if let (true, true, Some(TokenTree::Ident(name))) =
                (is_dollar, is_called(&trees, i + 1), trees.get(i + 1))
            {
                out.insert(name.to_string());
            }
            if is_arguments(trees.get(i + 1)) {
                out.extend(wrapped(tt));
            }
        }
    }
    out
}

/// The `f` of a `($f)` group — a metavariable wrapped in parentheses and
/// nothing else, the callee shape of `($f)(…)`.
/// Operation: one match over the group's trees, no own calls.
fn wrapped_metavariable(tt: &TokenTree) -> Option<String> {
    let TokenTree::Group(g) = tt else { return None };
    if g.delimiter() != Delimiter::Parenthesis {
        return None;
    }
    let inner: Vec<TokenTree> = g.stream().into_iter().collect();
    match inner.as_slice() {
        [TokenTree::Punct(dollar), TokenTree::Ident(name)] if dollar.as_char() == '$' => {
            Some(name.to_string())
        }
        _ => None,
    }
}
