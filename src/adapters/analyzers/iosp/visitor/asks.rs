//! Where TQ-005 asks a coverage report whether a piece of logic ran: at the
//! code it waits for before it decides, as `llvm-cov` counts it.
//!
//! `llvm-cov` counts no keyword, counts a `?` in the region of its way out,
//! and leaves gaps between regions; what follows an early exit (`x? + 1`)
//! starts a region of its own. So a piece of logic is asked, in order, at
//! the places that run only once what comes before them has run: the right
//! operand of an operator that needs both, the last argument of a call,
//! then where its expression starts. Blocks (labelled or `unsafe` too),
//! parentheses, `let`, `if` and `match` are looked into down to the
//! expression evaluated first; a closure or an async block is never asked
//! (it counts its calls); a macro is asked where it stands, then, as its
//! expansion is not seen, only for a run inside it.

use syn::spanned::Spanned;
use syn::{BinOp, Expr, Stmt};

use crate::adapters::analyzers::iosp::types::Ask;

/// The places to ask about `expr`, the most telling first.
/// Operation: a shape walk, recursion through the parts.
// qual:recursive
pub(super) fn asks(expr: &Expr) -> Vec<Ask> {
    match expr {
        Expr::Let(binding) => asks(&binding.expr),
        Expr::Paren(inner) => asks(&inner.expr),
        Expr::Group(inner) => asks(&inner.expr),
        Expr::Block(block) => statements(&block.block.stmts),
        Expr::Unsafe(block) => statements(&block.block.stmts),
        Expr::If(branch) => asks(&branch.cond),
        Expr::Match(choice) => asks(&choice.expr),
        Expr::Try(attempt) => asks(&attempt.expr),
        Expr::Closure(_) | Expr::Async(_) => Vec::new(),
        Expr::Macro(mac) => macro_call(mac.span()),
        Expr::Verbatim(tokens) if tokens.is_empty() => Vec::new(),
        Expr::Binary(binary) if short_circuits(&binary.op) => asks(&binary.left),
        Expr::Binary(binary) => [asks(&binary.right), asks(&binary.left)].concat(),
        Expr::Call(call) => called(call.args.last(), expr),
        Expr::MethodCall(call) => called(call.args.last(), expr),
        other => vec![at(other.span())],
    }
}

/// A `loop`'s places: its first statement that runs (a function it declares
/// runs when called, with a count of its own), else its keyword.
/// Operation: a search, the places delegated.
pub(super) fn of_loop(body: &[Stmt], keyword: proc_macro2::Span) -> Vec<Ask> {
    [statements(body), vec![at(keyword)]].concat()
}

/// The places of a block: those of its first statement that is no item.
/// Operation: a search, the places delegated.
// qual:recursive
fn statements(stmts: &[Stmt]) -> Vec<Ask> {
    let empty = |s: &&Stmt| matches!(s, Stmt::Expr(Expr::Verbatim(t), _) if t.is_empty());
    let first = stmts
        .iter()
        .find(|s| !matches!(s, Stmt::Item(_)) && !empty(s));
    match first {
        Some(Stmt::Expr(expr, _)) => asks(expr),
        Some(Stmt::Local(local)) => match &local.init {
            Some(init) => asks(&init.expr),
            None => vec![at(local.span())],
        },
        Some(Stmt::Macro(mac)) => macro_call(mac.span()),
        _ => Vec::new(),
    }
}

/// A call's places: its last argument, which runs only once the callee and
/// the arguments before it have, then where the call starts.
/// Operation: option handling, the places delegated.
fn called(last: Option<&Expr>, call: &Expr) -> Vec<Ask> {
    let argument = last.map(asks).unwrap_or_default();
    [argument, vec![at(call.span())]].concat()
}

/// Whether the right operand of `op` may not run (`&&`, `||`).
/// Operation: a shape test.
fn short_circuits(op: &BinOp) -> bool {
    matches!(op, BinOp::And(_) | BinOp::Or(_))
}

/// The place `span` starts at.
/// Operation: position reading.
fn at(span: proc_macro2::Span) -> Ask {
    let start = span.start();
    Ask::At((start.line, start.column))
}

/// A macro's places: where the call stands, which is plain code, then
/// whether anything inside it ran.
/// Operation: position reading.
fn macro_call(span: proc_macro2::Span) -> Vec<Ask> {
    vec![at(span), within(span)]
}

/// The code `span` covers, for a macro.
/// Operation: position reading.
fn within(span: proc_macro2::Span) -> Ask {
    let (start, end) = (span.start(), span.end());
    Ask::Within((start.line, start.column), (end.line, end.column))
}
