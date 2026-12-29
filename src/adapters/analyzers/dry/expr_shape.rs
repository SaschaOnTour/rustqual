//! Two shapes of an expression that are about a name rather than a value.

/// The path an expression is, however it is wrapped: `work`, `&work`, `(work)`.
/// Operation: unwrapping loop, no own calls.
pub(super) fn bare_path(expr: &syn::Expr) -> Option<&syn::Path> {
    bare_expr_path(expr).map(|e| &e.path)
}

/// `bare_path` with what may stand in front of it: in `<B>::q` the type `B`
/// is no segment of the path, it is its `qself`.
/// Operation: unwrapping loop, no own calls.
pub(super) fn bare_expr_path(expr: &syn::Expr) -> Option<&syn::ExprPath> {
    let mut inner = expr;
    loop {
        inner = match inner {
            syn::Expr::Reference(e) => &e.expr,
            syn::Expr::Paren(e) => &e.expr,
            syn::Expr::Group(e) => &e.expr,
            syn::Expr::Path(e) => return Some(e),
            _ => return None,
        };
    }
}

/// Whether this is a name or a field of one: `x`, `x.y.z`.
/// Operation: walk down the field accesses.
pub(super) fn is_named_place(expr: &syn::Expr) -> bool {
    let mut place = expr;
    while let syn::Expr::Field(field) = place {
        place = &field.base;
    }
    matches!(place, syn::Expr::Path(_))
}
