//! Where TQ-005 asks a coverage report whether a piece of logic ran: at the
//! code it waits for before it decides, as `llvm-cov` counts it.
//!
//! `llvm-cov` counts no keyword, counts a `?` in the region of its way out,
//! and leaves gaps between regions; what follows an early exit (`x? + 1`)
//! starts a region of its own. So a piece of logic that decides on a value
//! is asked, in order, at the places that run only once what comes before
//! them has run: the right operand of an operator that needs both, the last
//! argument of a call, then where its expression starts. Where a right
//! operand or last argument that ends in a `?` runs says only that it
//! began, as it may have left early: only a zero there decides. A `loop` decides
//! on nothing: it ran once its body was entered, so it is asked where its
//! first statement begins. Blocks (labelled or `unsafe` too), parentheses,
//! `let`, `if`, `match` and the loops are looked into down to the code
//! evaluated first; a statement that evaluates nothing (`let y;`, a closure
//! or an async block made, an item) is passed over, one under a `cfg` or a
//! macro asked only for a run inside it before the next; a closure, an async or a
//! `const` block is never asked (it counts its calls, or nothing); a macro
//! is asked where it stands, then, as its expansion is not seen, only for a
//! run inside it. At most `MOST` places are asked: each is a fallback for
//! the one before, and a long chain of operators would otherwise copy its
//! places at every level.

use syn::spanned::Spanned;
use syn::{BinOp, Expr, Stmt};

use crate::adapters::analyzers::iosp::types::Ask;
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
pub(super) fn of_loop(body: &[Stmt], keyword: proc_macro2::Span) -> Vec<Ask> {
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
        other => places.push(at(other.span())),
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
        last_part(&binary.right, places);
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
        last_part(argument, places);
    }
    places.push(at(call.span()));
}

/// The places of the part an expression evaluates last. Where one that
/// ends in a `?` runs says only that it began, as it may have left early,
/// and what waits for it has no place of its own (`1 + x?`): only a zero
/// there decides, else what the expression around it asks next.
/// Operation: shape test, the places delegated.
// qual:recursive
fn last_part(expr: &Expr, places: &mut Vec<Ask>) {
    let Expr::Try(attempt) = peeled(expr) else {
        return collect(expr, Until::Done, places);
    };
    let mut inside = Vec::new();
    collect(&attempt.expr, Until::Done, &mut inside);
    places.extend(inside.into_iter().filter_map(|ask| match ask {
        Ask::At(place) | Ask::Begun(place) => Some(Ask::Begun(place)),
        Ask::Within(..) => None,
    }));
}

/// `expr` without the parentheses around it.
/// Operation: a loop over the wrappers.
fn peeled(mut expr: &Expr) -> &Expr {
    while let Expr::Paren(syn::ExprParen { expr: inner, .. })
    | Expr::Group(syn::ExprGroup { expr: inner, .. }) = expr
    {
        expr = inner;
    }
    expr
}

/// The places of a block: those of its first statement that evaluates
/// something. A statement under a `cfg` may be absent from the build, and
/// where it stands the last region before it answers: another branch's; so
/// only a run inside it is asked, then the next statement. A statement
/// macro may expand to nothing, the same way: only a run inside it is asked
/// before the next statement, where it stands only after that.
/// Operation: a walk over the statements, the places delegated.
// qual:recursive
fn statements(stmts: &[Stmt], until: Until, places: &mut Vec<Ask>) {
    let mut standing = Vec::new();
    for stmt in stmts {
        if places.len() >= MOST {
            break;
        }
        if stmt_attrs(stmt).iter().any(|a| a.path().is_ident("cfg")) {
            places.push(within(stmt.span()));
            continue;
        }
        if let Some(span) = statement_macro(stmt) {
            places.push(within(span));
            standing.push(at(span));
            continue;
        }
        let before = places.len();
        statement(stmt, until, places);
        if places.len() > before {
            break;
        }
    }
    places.extend(standing);
}

/// The span of a statement that is a macro call.
/// Operation: shape test.
fn statement_macro(stmt: &Stmt) -> Option<proc_macro2::Span> {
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
fn at(span: proc_macro2::Span) -> Ask {
    let start = span.start();
    Ask::At((start.line, start.column))
}

/// A macro's places as an expression: where the call stands, which is plain
/// code, then whether anything inside it ran.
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
