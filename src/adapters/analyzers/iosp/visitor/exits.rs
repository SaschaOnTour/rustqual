//! Whether evaluating an expression may leave it early: through a `?`, a
//! `return`, a `break` or `continue`, or a macro that may hold any of them.
//! What only a closure, an `async` or a `const` block or an item holds is
//! not evaluated with it and does not count.

use proc_macro2::{TokenStream, TokenTree};
use syn::visit::Visit;

/// Macros of the standard library that leave nothing early themselves: their
/// input may, which the tokens tell.
const PLAIN_MACROS: [&str; 22] = [
    "assert",
    "assert_eq",
    "assert_ne",
    "cfg",
    "column",
    "concat",
    "dbg",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "eprint",
    "eprintln",
    "file",
    "format",
    "line",
    "matches",
    "print",
    "println",
    "stringify",
    "vec",
    "write",
    "writeln",
];

/// Whether evaluating `expr` may leave it before it is done.
/// Operation: the walk delegated.
pub(super) fn may_exit(expr: &syn::Expr) -> bool {
    let mut exits = Exits(false);
    exits.visit_expr(expr);
    exits.0
}

/// A walk that notes the first way out.
struct Exits(bool);

impl<'ast> Visit<'ast> for Exits {
    fn visit_expr_try(&mut self, _: &'ast syn::ExprTry) {
        self.0 = true;
    }
    fn visit_expr_return(&mut self, _: &'ast syn::ExprReturn) {
        self.0 = true;
    }
    fn visit_expr_break(&mut self, _: &'ast syn::ExprBreak) {
        self.0 = true;
    }
    fn visit_expr_continue(&mut self, _: &'ast syn::ExprContinue) {
        self.0 = true;
    }
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        let name = mac.path.segments.last().map(|s| s.ident.to_string());
        self.0 |= !name.is_some_and(|n| plain(&n)) || leaves_early(&mac.tokens);
    }
    fn visit_expr_closure(&mut self, _: &'ast syn::ExprClosure) {}
    fn visit_expr_async(&mut self, _: &'ast syn::ExprAsync) {}
    fn visit_expr_const(&mut self, _: &'ast syn::ExprConst) {}
    fn visit_item(&mut self, _: &'ast syn::Item) {}
}

/// Whether a macro of this name is one of the standard library's plain ones.
/// Operation: a lookup.
fn plain(name: &str) -> bool {
    PLAIN_MACROS.contains(&name)
}

/// Whether tokens hold a `?`, a `return`, a `break`, a `continue` or a
/// call of a macro that is not plain (`get!(x)` inside `matches!`).
/// Operation: a scan over the tokens, groups looked into.
// qual:recursive
fn leaves_early(tokens: &TokenStream) -> bool {
    let tokens: Vec<TokenTree> = tokens.clone().into_iter().collect();
    tokens.iter().enumerate().any(|(i, token)| match token {
        TokenTree::Punct(punct) => punct.as_char() == '?',
        TokenTree::Ident(ident) => {
            let name = ident.to_string();
            matches!(name.as_str(), "return" | "break" | "continue")
                || !plain(&name) && invoked(&tokens[i + 1..])
        }
        TokenTree::Group(group) => leaves_early(&group.stream()),
        TokenTree::Literal(_) => false,
    })
}

/// Whether the tokens after a name make it a macro call: a lone `!`, then
/// a group (`a != b` has a `!` joint with its `=`).
/// Operation: shape test.
fn invoked(after: &[TokenTree]) -> bool {
    use proc_macro2::Spacing;
    matches!(after, [TokenTree::Punct(bang), TokenTree::Group(_), ..]
        if bang.as_char() == '!' && bang.spacing() == Spacing::Alone)
}
