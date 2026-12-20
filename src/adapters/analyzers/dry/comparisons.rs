//! What is compared as a whole: the two sides of an `==`, what `contains` looks
//! for and where.
//!
//! An index names the `eq` behind a `==`, but that of `&Shape` or `Option<Shape>`
//! belongs to the standard library. It also prints the type of each value, so
//! the names the two sides go by are kept here for that.

use super::resolved::{place_of, Place};
use crate::adapters::shared::macro_tokens::recover_exprs;

/// A value that is compared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Operand {
    /// Where the name of the value stands: of a local, a field or a function.
    pub(crate) place: Place,
    /// What it is made from, in case its own type does not say: the `x` of
    /// `x.clone()` and of `Some(x)`.
    pub(crate) from: Vec<Operand>,
    /// Whether the type is that of `from` even if nothing is known about the
    /// function: `clone` is known for it, `len` is not.
    pub(crate) keeps_type: bool,
}

/// Methods that compare what they are called on and what they are given.
const COMPARING: [&str; 6] = ["contains", "dedup", "ends_with", "eq", "ne", "starts_with"];

/// Macros that do.
pub(super) const COMPARING_MACROS: [&str; 4] = [
    "assert_eq",
    "assert_ne",
    "debug_assert_eq",
    "debug_assert_ne",
];

/// Methods of the standard library that give back what they are called on, or
/// what that contains.
const KEEPING_TYPE: [&str; 48] = [
    "as_deref",
    "as_deref_mut",
    "as_mut",
    "as_ref",
    "as_slice",
    "borrow",
    "borrow_mut",
    "chain",
    "clone",
    "cloned",
    "collect",
    "copied",
    "expect",
    "filter",
    "find",
    "first",
    "get",
    "get_mut",
    "into_inner",
    "into_iter",
    "iter",
    "iter_mut",
    "last",
    "lock",
    "max_by_key",
    "min_by_key",
    "next",
    "next_back",
    "nth",
    "ok",
    "or",
    "or_else",
    "peek",
    "peekable",
    "pop",
    "read",
    "remove",
    "replace",
    "rev",
    "skip",
    "take",
    "to_owned",
    "to_vec",
    "unwrap",
    "unwrap_or",
    "unwrap_or_default",
    "unwrap_or_else",
    "write",
];

/// Methods that give back what the function they are given makes.
const MAPPING: [&str; 6] = [
    "and_then",
    "filter_map",
    "flat_map",
    "map",
    "map_or",
    "map_or_else",
];

/// The sides of `node` if it is an `==` or `!=`.
/// Operation: one match, own call in the closure.
pub(super) fn of_binary(node: &syn::ExprBinary) -> Vec<Operand> {
    let sides = || {
        [&node.left, &node.right]
            .map(|side| operands(side))
            .concat()
    };
    match node.op {
        syn::BinOp::Eq(_) | syn::BinOp::Ne(_) => sides(),
        _ => Vec::new(),
    }
}

/// Operation: one test, own call in the closure.
pub(super) fn of_method_call(node: &syn::ExprMethodCall) -> Vec<Operand> {
    let all = || std::iter::once(&*node.receiver).chain(&node.args);
    let of_function = || node.args.iter().flat_map(operands).collect();
    match COMPARING.iter().any(|name| node.method == name) {
        true => all().flat_map(operands).collect(),
        false if node.method == "dedup_by_key" => of_function(),
        false => Vec::new(),
    }
}

/// What a macro compares, where `is_own` says that it is one of the workspace
/// that does.
/// Operation: one test, own call in the closure.
pub(super) fn of_macro(path: &syn::Path, is_own: bool, arguments: &[syn::Expr]) -> Vec<Operand> {
    let last = path.segments.last();
    let compares = last.is_some_and(|s| COMPARING_MACROS.iter().any(|name| s.ident == name));
    let sides = match (is_own, compares) {
        (true, _) => arguments,
        // The rest is the message.
        (false, true) => &arguments[..arguments.len().min(2)],
        (false, false) => &[],
    };
    sides.iter().flat_map(operands).collect()
}

/// The names a value goes by.
/// Operation: one match, recursion in the closure.
fn operands(value: &syn::Expr) -> Vec<Operand> {
    use syn::Expr;
    let inside = |value: &Expr| operands(value);
    let place = |name: &syn::Ident| place_of(name);
    let of_path = |path: &syn::Path, from| {
        let name = path.segments.last().map(|segment| &segment.ident);
        let operand = |name| Operand {
            place: place(name),
            from,
            keeps_type: true,
        };
        name.map(operand).into_iter().collect()
    };
    match value {
        Expr::Path(path) => of_path(&path.path, Vec::new()),
        Expr::Struct(literal) => of_path(&literal.path, Vec::new()),
        Expr::Call(call) => match &*call.func {
            Expr::Path(path) => of_path(&path.path, call.args.iter().flat_map(inside).collect()),
            _ => Vec::new(),
        },
        Expr::Field(field) => match &field.member {
            syn::Member::Named(name) => vec![Operand {
                place: place(name),
                from: Vec::new(),
                keeps_type: true,
            }],
            syn::Member::Unnamed(_) => inside(&field.base),
        },
        Expr::MethodCall(call) => {
            let is_one_of = |names: &[&str]| names.iter().any(|name| call.method == name);
            let maps = is_one_of(&MAPPING);
            let from = match maps {
                true => call.args.iter().flat_map(inside).collect(),
                false => inside(&call.receiver),
            };
            vec![Operand {
                place: place(&call.method),
                from,
                keeps_type: maps || is_one_of(&KEEPING_TYPE),
            }]
        }
        Expr::Closure(function) => inside(&function.body),
        Expr::Array(array) => array.elems.iter().flat_map(inside).collect(),
        Expr::Tuple(tuple) => tuple.elems.iter().flat_map(inside).collect(),
        Expr::Await(inner) => inside(&inner.base),
        Expr::Group(inner) => inside(&inner.expr),
        Expr::Index(inner) => inside(&inner.expr),
        Expr::Paren(inner) => inside(&inner.expr),
        Expr::Reference(inner) => inside(&inner.expr),
        Expr::Try(inner) => inside(&inner.expr),
        Expr::Unary(inner) => inside(&inner.expr),
        _ => of_choice(value),
    }
}

/// What a value of several parts or branches goes by.
/// Operation: one match, recursion in the closure.
fn of_choice(value: &syn::Expr) -> Vec<Operand> {
    use syn::Expr;
    let inside = |value: &Expr| operands(value);
    let of_block = |block: &syn::Block| match block.stmts.last() {
        Some(syn::Stmt::Expr(value, None)) => inside(value),
        _ => Vec::new(),
    };
    let in_macro = |tokens| recover_exprs(tokens);
    let is_vec = |path: &syn::Path| path.segments.last().is_some_and(|s| s.ident == "vec");
    match value {
        Expr::Block(block) => of_block(&block.block),
        Expr::If(choice) => {
            let other = choice.else_branch.iter();
            let other = other.flat_map(|(_, other)| inside(other)).collect();
            [of_block(&choice.then_branch), other].concat()
        }
        Expr::Match(choice) => {
            let arms = choice.arms.iter();
            arms.flat_map(|arm| inside(&arm.body)).collect()
        }
        Expr::Repeat(array) => inside(&array.expr),
        Expr::Macro(list) if is_vec(&list.mac.path) => {
            in_macro(&list.mac.tokens).iter().flat_map(inside).collect()
        }
        _ => Vec::new(),
    }
}
