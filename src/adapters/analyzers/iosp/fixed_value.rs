//! Functions that stand for a constant: `fn port() -> u16 { 8080 }`.

use crate::adapters::shared::macro_tokens::recover_exprs;
use syn::ext::IdentExt;
use syn::visit::Visit;
use syn::{Expr, Stmt};

/// What gives back the same value as another type.
const CONVERSIONS: [&str; 4] = ["into", "to_owned", "to_string", "to_vec"];

/// Macros that make a list of what they are given, and do nothing else.
const LISTS: [&str; 4] = ["vec", "smallvec", "tiny_vec", "array_vec"];

/// What an associated function is called that makes a value of its type from what it
/// is given: `Duration::from_secs`, `Vec::with_capacity`, `Default::default`. Not
/// `Instant::now`, nor `TcpListener::bind`.
const MAKERS: [&str; 5] = ["default", "new", "from", "from_", "with_"];

/// The types with a lower-case name that have associated functions.
const PRIMITIVES: [&str; 17] = [
    "bool", "char", "f32", "f64", "i8", "i16", "i32", "i64", "i128", "isize", "str", "u8", "u16",
    "u32", "u64", "u128", "usize",
];

/// Whether a trivial function does nothing but give back a value that is always the
/// same. Its name says what the numbers in it are, as that of a `const` does.
/// Operation: shape of the body, own calls in closures.
pub(super) fn is_fixed_value(signature: &syn::Signature, body: &syn::Block) -> bool {
    let gives_back = matches!(signature.output, syn::ReturnType::Type(..));
    let taken = taken_from_caller(signature);
    let is_fixed = |value: &Expr| is_fixed(value, &taken);
    match body.stmts.as_slice() {
        [Stmt::Expr(Expr::Return(value), _)] => value.expr.as_deref().is_some_and(is_fixed),
        [Stmt::Expr(value, None)] => gives_back && is_fixed(value),
        _ => false,
    }
}

/// What the caller hands in: every name the parameter patterns bind, `self`, and the
/// `const` generics.
/// Operation: pattern walk, own calls hidden in the visitor.
fn taken_from_caller(signature: &syn::Signature) -> Vec<String> {
    let mut bound = Bound::default();
    signature
        .inputs
        .iter()
        .for_each(|arg| bound.visit_fn_arg(arg));
    let consts = signature.generics.const_params();
    let consts = consts.map(|param| param.ident.unraw().to_string());
    bound.0.into_iter().chain(consts).collect()
}

/// The names a parameter list binds.
#[derive(Default)]
struct Bound(Vec<String>);

impl<'ast> Visit<'ast> for Bound {
    fn visit_pat_ident(&mut self, node: &'ast syn::PatIdent) {
        self.0.push(node.ident.unraw().to_string());
        syn::visit::visit_pat_ident(self, node);
    }

    fn visit_receiver(&mut self, node: &'ast syn::Receiver) {
        self.0.push("self".to_string());
        syn::visit::visit_receiver(self, node);
    }
}

/// Whether nothing in the value is `taken` from the caller, or made by a call that may
/// do anything.
/// Operation: what the value is made of, recursion and own calls in closures.
fn is_fixed(value: &Expr, taken: &[String]) -> bool {
    let is_part_fixed = |part: &Expr| is_fixed(part, taken);
    let all = |parts: &[&Expr]| parts.iter().all(|part| is_part_fixed(part));
    let each =
        |parts: &syn::punctuated::Punctuated<Expr, syn::Token![,]>| parts.iter().all(is_part_fixed);
    // No statement stands before the value, so what is no parameter is an item.
    let is_item = |path: &syn::Path| {
        let mut taken = taken.iter();
        path.get_ident()
            .is_none_or(|name| taken.all(|taken| name.unraw() != taken))
    };
    let calls_maker = |function: &Expr| match function {
        Expr::Path(path) => is_item(&path.path) && is_maker(&path.path, path.qself.as_ref()),
        _ => false,
    };
    let is_conversion = |call: &syn::ExprMethodCall| {
        call.args.is_empty() && CONVERSIONS.iter().any(|name| call.method == name)
    };
    let is_list = |path: &syn::Path| {
        let last = path.segments.last();
        last.is_some_and(|last| LISTS.iter().any(|list| last.ident.unraw() == list))
    };
    let parts_of = |mac: &syn::Macro| recover_exprs(&mac.tokens);
    let gives = |block: &syn::Block| match block.stmts.as_slice() {
        [Stmt::Expr(value, None)] => is_part_fixed(value),
        _ => false,
    };
    match value {
        Expr::Lit(_) => true,
        Expr::Path(path) => is_item(&path.path),
        Expr::Call(call) => calls_maker(&call.func) && each(&call.args),
        Expr::MethodCall(call) => is_conversion(call) && all(&[&call.receiver]),
        Expr::Macro(list) => {
            is_list(&list.mac.path) && parts_of(&list.mac).iter().all(is_part_fixed)
        }
        Expr::Struct(value) => {
            let fields = value.fields.iter().map(|field| &field.expr);
            fields.chain(value.rest.as_deref()).all(is_part_fixed)
        }
        Expr::Range(value) => value.start.iter().chain(&value.end).all(|end| all(&[end])),
        Expr::Array(value) => each(&value.elems),
        Expr::Tuple(value) => each(&value.elems),
        Expr::Repeat(value) => all(&[&value.expr, &value.len]),
        Expr::Index(value) => all(&[&value.expr, &value.index]),
        Expr::Block(value) => gives(&value.block),
        Expr::Const(value) => gives(&value.block),
        Expr::Cast(value) => all(&[&value.expr]),
        Expr::Group(value) => all(&[&value.expr]),
        Expr::Paren(value) => all(&[&value.expr]),
        Expr::Reference(value) => all(&[&value.expr]),
        Expr::Unary(value) => all(&[&value.expr]),
        _ => false,
    }
}

/// A variant or a tuple struct (`Some`, `Shape::Circle`), or an associated function
/// of a type named like one of the `MAKERS` (`Duration::from_secs`, `u32::from`). Not
/// `start`, nor `Instant::now`, which may give another value each time, nor
/// `pool::with_size`, which is no type's. In `<Duration>::from_secs` the type
/// stands in front.
/// Operation: shape of the last two names, no own calls.
fn is_maker(path: &syn::Path, qself: Option<&syn::QSelf>) -> bool {
    let mut names = (path
        .segments
        .iter()
        .rev()
        .chain(qself.and_then(type_in_front)))
    .map(|segment| segment.ident.unraw().to_string());
    let (Some(name), owner) = (names.next(), names.next()) else {
        return false;
    };
    let is_named_like = |maker: &&str| match maker.strip_suffix('_') {
        Some(_) => name.starts_with(maker),
        None => name == *maker,
    };
    name.starts_with(char::is_uppercase)
        || (owner.is_some_and(is_type) && MAKERS.iter().any(is_named_like))
}

/// The name of the type in `<Duration>::from_secs`.
/// Operation: shape lookup, no own calls.
fn type_in_front(qself: &syn::QSelf) -> Option<&syn::PathSegment> {
    match &*qself.ty {
        syn::Type::Path(ty) => ty.path.segments.last(),
        _ => None,
    }
}

/// Whether `name` is that of a type: `Duration`, `Self`, `u32`.
/// Operation: case and list lookup, no own calls.
fn is_type(name: String) -> bool {
    name.starts_with(char::is_uppercase) || PRIMITIVES.contains(&name.as_str())
}
