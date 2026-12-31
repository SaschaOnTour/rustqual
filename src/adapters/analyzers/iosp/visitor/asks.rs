//! Where TQ-005 asks a coverage report whether a piece of logic ran: at the
//! code it waits for before it decides, as `llvm-cov` counts it.
//!
//! `llvm-cov` counts no keyword, counts a `?` in the region of its way out,
//! and leaves gaps between regions; what follows an early exit (`x? + 1`)
//! starts a region of its own. So a piece of logic that decides on a value
//! is asked, in order, at the places that run only once what comes before
//! them has run: the right operand of an operator that needs both, the last
//! argument of a call, then where its expression starts. A run there says
//! the logic ran, though code that may leave early (`1 + x?`) may have left
//! before it: a missed finding at most; a zero says it never ran. A `loop`
//! decides on nothing: it ran once its body was entered, so it is asked where its
//! first statement begins. Blocks (labelled or `unsafe` too), parentheses,
//! `let`, `if`, `match` and the loops are looked into down to the code
//! evaluated first; a statement that evaluates nothing (`let y;`, a closure
//! or an async block made, an item) is passed over; the statements under a
//! `cfg` or `cfg_attr` and the statement macros before the first other one
//! are asked as one, only for a run inside them, before it; a closure, an
//! async or a `const` block is never asked (it counts its calls, or
//! nothing); a macro is asked where it stands, then, as its expansion is
//! not seen, only for a run inside it. At most `MOST` places are asked:
//! each is a fallback for the one before, and a long chain of operators
//! would otherwise copy its places at every level.

use proc_macro2::{Delimiter, Span, TokenTree};
use quote::ToTokens;
use syn::spanned::Spanned;
use syn::{BinOp, Expr, Stmt};

use crate::adapters::analyzers::iosp::types::Ask;
use crate::adapters::shared::cfg_test::applied_metas;
use crate::adapters::shared::item_shape::stmt_attrs;

/// How many places a piece of logic is asked at, at most.
const MOST: usize = 8;

/// What a piece of logic waits for: the value its code gives, or only that
/// its code began.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Until {
    Done,
    Begun,
}

/// The places to ask about `expr`, the most telling first.
/// Operation: the collection delegated.
pub(super) fn asks(expr: &Expr) -> Vec<Ask> {
    let mut places = Vec::new();
    collect(expr, Until::Done, &mut places);
    places.truncate(MOST);
    places
}

/// A `loop`'s places: where its first statement that evaluates something
/// begins, then its keyword (which the code around the loop covers).
/// Operation: the collection delegated.
pub(super) fn of_loop(body: &[Stmt], keyword: Span) -> Vec<Ask> {
    let mut places = Vec::new();
    statements(body, Until::Begun, &mut places);
    places.truncate(MOST - 1);
    places.push(at(keyword));
    places
}

/// Adds the places of `expr` to `places`, up to `MOST`.
/// Operation: a shape walk, recursion through the parts.
// qual:recursive
fn collect(expr: &Expr, until: Until, places: &mut Vec<Ask>) {
    if places.len() >= MOST {
        return;
    }
    match expr {
        Expr::Let(binding) => collect(&binding.expr, until, places),
        Expr::Paren(inner) => collect(&inner.expr, until, places),
        Expr::Group(inner) => collect(&inner.expr, until, places),
        Expr::Block(block) => statements(&block.block.stmts, until, places),
        Expr::Unsafe(block) => statements(&block.block.stmts, until, places),
        Expr::Loop(looped) => statements(&looped.body.stmts, Until::Begun, places),
        Expr::If(branch) => collect(&branch.cond, until, places),
        Expr::While(looped) => collect(&looped.cond, until, places),
        Expr::ForLoop(looped) => collect(&looped.expr, until, places),
        Expr::Match(choice) => collect(&choice.expr, until, places),
        Expr::Try(attempt) => collect(&attempt.expr, until, places),
        Expr::Closure(_) | Expr::Async(_) | Expr::Const(_) => {}
        Expr::Macro(mac) => places.extend(macro_call(mac.span())),
        Expr::Verbatim(tokens) if tokens.is_empty() => {}
        Expr::Binary(binary) => operands(binary, until, places),
        Expr::Call(call) => called(call.args.last(), expr, until, places),
        Expr::MethodCall(call) => called(call.args.last(), expr, until, places),
        other => places.push(at_expression(other)),
    }
}

/// An operator's places: one that needs both operands waits for its right
/// one, which runs only once the left one has; `&&` and `||` only for the
/// left one, as the right one may not run. Begun, the left one.
/// Operation: operator dispatch, the places delegated.
// qual:recursive
fn operands(binary: &syn::ExprBinary, until: Until, places: &mut Vec<Ask>) {
    let both = !matches!(binary.op, BinOp::And(_) | BinOp::Or(_));
    if both && until == Until::Done {
        collect(&binary.right, until, places);
    }
    collect(&binary.left, until, places);
}

/// A call's places: its last argument, which runs only once the callee and
/// the arguments before it have, then where the call starts; begun, only
/// where it starts.
/// Operation: mode dispatch, the places delegated.
// qual:recursive
fn called(last: Option<&Expr>, call: &Expr, until: Until, places: &mut Vec<Ask>) {
    if let (Some(argument), Until::Done) = (last, until) {
        collect(argument, until, places);
    }
    places.push(at_expression(call));
}

/// The places of a block: those of its first statement that evaluates
/// something. A statement under a `cfg` (or a `cfg_attr` that gives one)
/// may be absent from the build, and where it stands the last region
/// before it answers: another branch's. A statement macro may expand to
/// nothing, the same way. So the run of such statements before the first
/// other one is asked as one, for a run inside it, then that statement;
/// where each macro stands only after that. An item between them ends the
/// run: its code runs where it is called, not there.
/// Operation: a walk over the statements, the places delegated.
// qual:recursive
fn statements(stmts: &[Stmt], until: Until, places: &mut Vec<Ask>) {
    let mut skipped: Option<(Span, Span)> = None;
    let mut runs = Vec::new();
    let mut standing = Vec::new();
    for stmt in stmts {
        if matches!(stmt, Stmt::Item(_)) {
            runs.extend(skipped.take().map(|(first, last)| between(first, last)));
            continue;
        }
        let macro_call = statement_macro(stmt);
        if macro_call.is_some() || configured(stmt) {
            let span = stmt.span();
            skipped = Some(skipped.map_or((span, span), |(first, _)| (first, span)));
            standing.extend(macro_call.map(at));
            continue;
        }
        let mut own = Vec::new();
        statement(stmt, until, &mut own);
        if !own.is_empty() {
            runs.extend(skipped.take().map(|(first, last)| between(first, last)));
            places.extend(runs);
            places.extend(own);
            places.extend(standing);
            return;
        }
    }
    runs.extend(skipped.map(|(first, last)| between(first, last)));
    places.extend(runs);
    places.extend(standing);
}

/// Whether a statement stands under a `cfg`, or a `cfg_attr` that may give
/// it one at any depth; one that only sets a lint leaves it in every build.
/// Operation: attribute tests, the unwrapping delegated.
fn configured(stmt: &Stmt) -> bool {
    let gives_cfg =
        |metas: Vec<(syn::Meta, bool)>| metas.iter().any(|(m, _)| m.path().is_ident("cfg"));
    stmt_attrs(stmt).iter().any(|a| gives_cfg(applied_metas(a)))
}

/// The span of a statement that is a macro call.
/// Operation: shape test.
fn statement_macro(stmt: &Stmt) -> Option<Span> {
    match stmt {
        Stmt::Macro(mac) => Some(mac.span()),
        Stmt::Expr(Expr::Macro(mac), _) => Some(mac.span()),
        _ => None,
    }
}

/// Adds the places of one statement; none for one that evaluates nothing
/// (`let y;`, an item).
/// Operation: statement dispatch, the places delegated.
// qual:recursive
fn statement(stmt: &Stmt, until: Until, places: &mut Vec<Ask>) {
    match stmt {
        Stmt::Expr(expr, _) => collect(expr, until, places),
        Stmt::Local(local) => {
            if let Some(init) = &local.init {
                collect(&init.expr, until, places);
            }
        }
        Stmt::Macro(_) | Stmt::Item(_) => {}
    }
}

/// The place `span` starts at.
/// Operation: position reading.
fn at(span: Span) -> Ask {
    let start = span.start();
    Ask::At((start.line, start.column))
}

/// Where `expr`'s code starts: after the attributes in front of it, which
/// run nothing, whichever node syn hangs them on (a statement's go to the
/// inner expression of a cast or the left side of an assignment). No
/// expression starts with `#` otherwise, so every leading `#` and the
/// brackets after it are skipped.
/// Operation: token reading.
fn at_expression(expr: &Expr) -> Ask {
    let mut tokens = expr.to_token_stream().into_iter().peekable();
    while let Some(TokenTree::Punct(hash)) = tokens.peek() {
        if hash.as_char() != '#' {
            break;
        }
        tokens.next();
        tokens.next_if(|t| matches!(t, TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket));
    }
    at(tokens
        .next()
        .map_or_else(|| expr.span(), |token| token.span()))
}

/// A macro's places as an expression: where the call stands, which is plain
/// code, then whether anything inside it ran.
/// Operation: position reading.
fn macro_call(span: Span) -> Vec<Ask> {
    vec![at(span), within(span)]
}

/// The code `span` covers, for a macro.
/// Operation: position reading.
fn within(span: Span) -> Ask {
    between(span, span)
}

/// The code from where `first` starts to where `last` ends.
/// Operation: position reading.
fn between(first: Span, last: Span) -> Ask {
    let (start, end) = (first.start(), last.end());
    Ask::Within((start.line, start.column), (end.line, end.column))
}
