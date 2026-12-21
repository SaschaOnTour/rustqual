//! Numbers in a body: the magic-number part of the walk.

use syn::Expr;

use super::BodyVisitor;

/// Numeric literals (and negated numeric literals): magic-number detection.
/// A `-1` is recorded as a unit to avoid double-counting the inner literal.
/// Operation: literal-shape match + record.
pub(super) fn walk_literal(v: &mut BodyVisitor<'_>, expr: &Expr) {
    match expr {
        Expr::Lit(expr_lit) => {
            record_numeric_lit(v, &expr_lit.lit, "");
            syn::visit::visit_expr(v, expr);
        }
        Expr::Unary(expr_unary) => {
            if matches!(expr_unary.op, syn::UnOp::Neg(_)) {
                if let Expr::Lit(expr_lit) = &*expr_unary.expr {
                    if matches!(expr_lit.lit, syn::Lit::Int(_) | syn::Lit::Float(_)) {
                        record_numeric_lit(v, &expr_lit.lit, "-");
                        // Skip default recursion — inner literal already handled.
                        return;
                    }
                }
            }
            syn::visit::visit_expr(v, expr);
        }
        _ => {}
    }
}

/// Record an int/float literal as a magic number, with an optional sign prefix.
/// Operation: literal-kind match + record.
fn record_numeric_lit(v: &mut BodyVisitor<'_>, lit: &syn::Lit, prefix: &str) {
    match lit {
        syn::Lit::Int(lit_int) => {
            v.record_magic_number(
                format!("{prefix}{}", lit_int.base10_digits()),
                lit_int.span(),
            );
        }
        syn::Lit::Float(lit_float) => {
            v.record_magic_number(
                format!("{prefix}{}", lit_float.base10_digits()),
                lit_float.span(),
            );
        }
        _ => {}
    }
}
