//! The `BodyVisitor` expression walk.
//!
//! `visit_expr` is a pure dispatch table; the per-category walk steps are
//! free functions taking `&mut BodyVisitor` rather than methods. They are
//! decomposition of one walk, not separate responsibilities of the type, so
//! keeping them out of the inherent-method surface keeps the struct's SRP
//! footprint honest (a metrics-collecting visitor already carries many fields).

use syn::spanned::Spanned;
use syn::visit::Visit;
use syn::{Expr, ExprCall, ExprMethodCall};

use super::counts::{count_panic, walk_test_only};
use super::literals::walk_literal;
use super::{is_delegation_only_body, is_match_dispatch, is_trivial_match_arm, BodyVisitor};
use crate::adapters::analyzers::iosp::local_items::declared_in;
use crate::adapters::analyzers::iosp::types::CallOccurrence;
use crate::adapters::shared::cfg_test::has_cfg_test;
use crate::adapters::shared::item_shape::{expr_attrs, item_attrs, stmt_attrs};

impl<'a, 'ast> Visit<'ast> for BodyVisitor<'a> {
    /// An expression only a test build has is test code.
    fn visit_expr(&mut self, expr: &'ast Expr) {
        match has_cfg_test(expr_attrs(expr)) {
            true => walk_test_only(self, |v| walk_expr(v, expr)),
            false => walk_expr(self, expr),
        }
    }

    /// A `match` arm only a test build has is test code.
    fn visit_arm(&mut self, arm: &'ast syn::Arm) {
        match has_cfg_test(&arm.attrs) {
            true => walk_test_only(self, |v| syn::visit::visit_arm(v, arm)),
            false => syn::visit::visit_arm(self, arm),
        }
    }

    /// A field value only a test build has is test code.
    fn visit_field_value(&mut self, field: &'ast syn::FieldValue) {
        match has_cfg_test(&field.attrs) {
            true => walk_test_only(self, |v| syn::visit::visit_field_value(v, field)),
            false => syn::visit::visit_field_value(self, field),
        }
    }

    /// A macro that runs is an expression, or a statement if a `;` follows. One in
    /// the place of a type or a pattern runs nothing.
    fn visit_expr_macro(&mut self, node: &'ast syn::ExprMacro) {
        count_panic(self, &node.mac);
        syn::visit::visit_expr_macro(self, node);
    }

    /// The statement form of `visit_expr_macro`.
    fn visit_stmt_macro(&mut self, node: &'ast syn::StmtMacro) {
        count_panic(self, &node.mac);
        syn::visit::visit_stmt_macro(self, node);
    }

    /// A statement only a test build has is test code.
    fn visit_stmt(&mut self, stmt: &'ast syn::Stmt) {
        let attrs = match stmt {
            syn::Stmt::Item(item) => item_attrs(item),
            _ => stmt_attrs(stmt),
        };
        match has_cfg_test(attrs) {
            true => walk_test_only(self, |v| syn::visit::visit_stmt(v, stmt)),
            false => syn::visit::visit_stmt(self, stmt),
        }
    }

    /// The ends of `200..=299 =>` are no magic numbers, as `200 =>` is none. That one
    /// is no expression and does not get here at all. A macro in the place of a
    /// pattern runs nothing.
    fn visit_pat(&mut self, pat: &'ast syn::Pat) {
        if !matches!(pat, syn::Pat::Range(_) | syn::Pat::Macro(_)) {
            syn::visit::visit_pat(self, pat);
        }
    }

    /// A function declared inside the body is measured on its own, so are the
    /// functions of an `impl`, a trait or a module there: none of them is part
    /// of this body (`nested::items_in_blocks`).
    fn visit_item_fn(&mut self, _: &'ast syn::ItemFn) {}

    /// See `visit_item_fn`.
    fn visit_item_impl(&mut self, _: &'ast syn::ItemImpl) {}

    /// See `visit_item_fn`.
    fn visit_item_trait(&mut self, _: &'ast syn::ItemTrait) {}

    /// See `visit_item_fn`.
    fn visit_item_mod(&mut self, _: &'ast syn::ItemMod) {}

    /// What a block declares, calls inside it can reach.
    fn visit_block(&mut self, block: &'ast syn::Block) {
        self.visible.push(declared_in(block));
        syn::visit::visit_block(self, block);
        self.visible.pop();
    }

    /// Track const item context to suppress magic number detection.
    fn visit_item_const(&mut self, i: &'ast syn::ItemConst) {
        self.in_const_context += 1;
        syn::visit::visit_item_const(self, i);
        self.in_const_context -= 1;
    }

    /// Track static item context to suppress magic number detection.
    fn visit_item_static(&mut self, i: &'ast syn::ItemStatic) {
        self.in_const_context += 1;
        syn::visit::visit_item_static(self, i);
        self.in_const_context -= 1;
    }
}

/// One expression: boolean tracking, then the walk step of its category.
/// Operation: dispatch over the variant.
fn walk_expr(v: &mut BodyVisitor<'_>, expr: &Expr) {
    // Reset boolean alternation tracking for non-boolean expressions.
    if !matches!(expr, Expr::Binary(b) if matches!(b.op, syn::BinOp::And(_) | syn::BinOp::Or(_))) {
        v.last_boolean_op = None;
    }

    // Pure dispatch: each walk step normalizes one related group of variants.
    match expr {
        Expr::If(_) | Expr::Match(_) => walk_branch(v, expr),
        Expr::ForLoop(_) | Expr::While(_) | Expr::Loop(_) => walk_loop(v, expr),
        Expr::Try(_) => walk_try(v, expr),
        Expr::Binary(_) => walk_binary(v, expr),
        Expr::Unsafe(_) | Expr::Closure(_) | Expr::Async(_) | Expr::Await(_) => {
            walk_scoped(v, expr)
        }
        Expr::Index(_) => walk_index(v, expr),
        Expr::Lit(_) | Expr::Unary(_) => walk_literal(v, expr),
        Expr::Call(_) => walk_call(v, expr),
        Expr::MethodCall(_) => walk_method_call(v, expr),
        _ => syn::visit::visit_expr(v, expr),
    }
}

/// `if` / `match` branching: complexity + nesting + logic, then recurse.
/// Operation: per-variant metric updates.
fn walk_branch(v: &mut BodyVisitor<'_>, expr: &Expr) {
    match expr {
        Expr::If(expr_if) => {
            // Complexity: always tracked (regardless of closure leniency)
            v.cognitive_complexity += 1 + v.nesting_depth;
            v.cyclomatic_complexity += 1;
            v.record_hotspot("if", expr_if.if_token.span);
            // IOSP: respects closure leniency
            v.record_logic("if", expr_if.if_token.span);
            v.enter_nesting();
            syn::visit::visit_expr(v, expr);
            v.exit_nesting();
        }
        Expr::Match(expr_match) => {
            v.cognitive_complexity += 1 + v.nesting_depth;
            // Cyclomatic: only non-trivial arms count (trivial lookup arms excluded)
            let non_trivial = expr_match
                .arms
                .iter()
                .filter(|arm| !is_trivial_match_arm(arm))
                .count();
            v.cyclomatic_complexity += non_trivial.saturating_sub(1);
            v.record_hotspot("match", expr_match.match_token.span);
            if !is_match_dispatch(&expr_match.arms) {
                v.record_logic("match", expr_match.match_token.span);
            }
            v.enter_nesting();
            syn::visit::visit_expr(v, expr);
            v.exit_nesting();
        }
        _ => {}
    }
}

/// `for` / `while` / `loop`: complexity + nesting + logic, then recurse.
/// Operation: per-variant metric updates.
fn walk_loop(v: &mut BodyVisitor<'_>, expr: &Expr) {
    match expr {
        Expr::ForLoop(expr_for) => {
            v.cognitive_complexity += 1 + v.nesting_depth;
            v.cyclomatic_complexity += 1;
            v.record_hotspot("for", expr_for.for_token.span);
            if !is_delegation_only_body(&expr_for.body.stmts) {
                v.record_logic("for", expr_for.for_token.span);
            }
            // Skip logic detection in the iterator expression (range, .len(), etc.)
            v.in_for_iter = true;
            v.visit_expr(&expr_for.expr);
            v.in_for_iter = false;
            v.visit_pat(&expr_for.pat);
            v.enter_nesting();
            v.visit_block(&expr_for.body);
            v.exit_nesting();
        }
        Expr::While(expr_while) => {
            v.cognitive_complexity += 1 + v.nesting_depth;
            v.cyclomatic_complexity += 1;
            v.record_hotspot("while", expr_while.while_token.span);
            v.record_logic("while", expr_while.while_token.span);
            v.enter_nesting();
            syn::visit::visit_expr(v, expr);
            v.exit_nesting();
        }
        Expr::Loop(expr_loop) => {
            v.cognitive_complexity += 1 + v.nesting_depth;
            v.cyclomatic_complexity += 1;
            v.record_hotspot("loop", expr_loop.loop_token.span);
            v.record_logic("loop", expr_loop.loop_token.span);
            v.enter_nesting();
            syn::visit::visit_expr(v, expr);
            v.exit_nesting();
        }
        _ => {}
    }
}

/// `?` operator: logic only under `strict_error_propagation`, then recurse.
/// Operation: config gate + recurse.
fn walk_try(v: &mut BodyVisitor<'_>, expr: &Expr) {
    if let Expr::Try(expr_try) = expr {
        if v.config.strict_error_propagation {
            v.record_logic("?", expr_try.question_token.span());
        }
    }
    syn::visit::visit_expr(v, expr);
}

/// Binary operators: record arithmetic/boolean/comparison/bitwise as logic,
/// track boolean-operator complexity, then recurse.
/// Operation: logic-kind classification + alternation tracking.
fn walk_binary(v: &mut BodyVisitor<'_>, expr: &Expr) {
    if let Expr::Binary(expr_bin) = expr {
        if let Some(kind) = binary_logic_kind(&expr_bin.op) {
            v.record_logic(kind, expr_bin.op.span());
        }
        track_boolean_op(v, &expr_bin.op);
    }
    syn::visit::visit_expr(v, expr);
}

/// `&&` / `||`: add to cyclomatic complexity and charge a cognitive cost when
/// the boolean operator alternates from the previous one. Operation: arithmetic.
fn track_boolean_op(v: &mut BodyVisitor<'_>, op: &syn::BinOp) {
    let is_and = match op {
        syn::BinOp::And(_) => true,
        syn::BinOp::Or(_) => false,
        _ => return,
    };
    v.cyclomatic_complexity += 1;
    if let Some(last) = v.last_boolean_op {
        if last != is_and {
            v.cognitive_complexity += 1;
        }
    }
    v.last_boolean_op = Some(is_and);
}

/// `unsafe` / closures / async blocks / `.await`: depth tracking, then recurse.
/// Operation: per-variant depth bookkeeping.
fn walk_scoped(v: &mut BodyVisitor<'_>, expr: &Expr) {
    match expr {
        Expr::Unsafe(_) => {
            v.unsafe_block_count += 1;
            syn::visit::visit_expr(v, expr);
        }
        Expr::Closure(_) => {
            v.closure_depth += 1;
            syn::visit::visit_expr(v, expr);
            v.closure_depth -= 1;
        }
        Expr::Async(_) => {
            v.async_block_depth += 1;
            syn::visit::visit_expr(v, expr);
            v.async_block_depth -= 1;
        }
        // `.await` is not logic — recurse without bookkeeping.
        _ => syn::visit::visit_expr(v, expr),
    }
}

/// Array index: suppress magic-number detection inside the index expression.
/// Operation: context-flagged recursion (no default recurse).
fn walk_index(v: &mut BodyVisitor<'_>, expr: &Expr) {
    if let Expr::Index(expr_index) = expr {
        v.visit_expr(&expr_index.expr);
        v.in_index_context += 1;
        v.visit_expr(&expr_index.index);
        v.in_index_context -= 1;
    }
}

/// Free-function calls: record own-function calls (honouring leniency and
/// `allow_recursion`), then recurse. Operation: name resolution + own-call push.
fn walk_call(v: &mut BodyVisitor<'_>, expr: &Expr) {
    // The predicate own-calls live in a closure so this stays an Operation
    // (closure-internal calls are lenient), not an IOSP Violation.
    let resolve = |s: &BodyVisitor<'_>, func: &Expr| -> Option<CallOccurrence> {
        if s.in_lenient_nested_context() {
            return None;
        }
        let name = BodyVisitor::extract_call_name(func)?;
        let recursive = s.config.allow_recursion && s.is_recursive_call(&name);
        let extern_path = matches!(func, Expr::Path(p) if p.path.leading_colon.is_some());
        let own = s.scope.is_own_function(&name) && !s.imported_from_outside(&name, extern_path);
        (!recursive && own).then(|| CallOccurrence {
            local: s.local_target(&name),
            name,
            line: func.span().start().line,
        })
    };
    if let Expr::Call(ExprCall { func, .. }) = expr {
        if let Some(occ) = resolve(v, func) {
            v.own_calls.push(occ);
        }
    }
    syn::visit::visit_expr(v, expr);
}

/// Method calls: error-handling counts (always) + own-method calls (honouring
/// leniency, iterator adaptors, and `allow_recursion`), then recurse.
/// Operation: method-name classification + own-call push.
fn walk_method_call(v: &mut BodyVisitor<'_>, expr: &Expr) {
    let Expr::MethodCall(ExprMethodCall {
        method, receiver, ..
    }) = expr
    else {
        return;
    };
    let method_name = method.to_string();
    // Error handling: count in ALL contexts (including closures)
    match method_name.as_str() {
        "unwrap" => v.unwrap_count += 1,
        "expect" => v.expect_count += 1,
        _ => {}
    }
    // Predicate own-calls hidden in a closure (lenient) — keeps this an Operation.
    let resolve = |s: &BodyVisitor<'_>| -> Option<CallOccurrence> {
        if s.in_lenient_nested_context() {
            return None;
        }
        let is_iterator = BodyVisitor::is_iterator_method(&method_name);
        let recursive = s.config.allow_recursion && s.is_recursive_call(&method_name);
        let skip = (is_iterator && !s.config.strict_iterator_chains) || recursive;
        let name = format!(".{method_name}()");
        (!skip && s.is_type_resolved_own_method(&method_name, receiver)).then(|| CallOccurrence {
            local: s.local_target(&name),
            name,
            line: method.span().start().line,
        })
    };
    if let Some(occ) = resolve(v) {
        v.own_calls.push(occ);
    }
    syn::visit::visit_expr(v, expr);
}

/// Classify a binary operator as the IOSP "logic kind" it represents, if any.
/// Operation: pure operator-group lookup.
fn binary_logic_kind(op: &syn::BinOp) -> Option<&'static str> {
    use syn::BinOp;
    match op {
        BinOp::Add(_) | BinOp::Sub(_) | BinOp::Mul(_) | BinOp::Div(_) | BinOp::Rem(_) => {
            Some("arithmetic")
        }
        BinOp::And(_) | BinOp::Or(_) => Some("boolean_op"),
        BinOp::Eq(_) | BinOp::Ne(_) | BinOp::Lt(_) | BinOp::Le(_) | BinOp::Gt(_) | BinOp::Ge(_) => {
            Some("comparison")
        }
        BinOp::BitAnd(_) | BinOp::BitOr(_) | BinOp::BitXor(_) | BinOp::Shl(_) | BinOp::Shr(_) => {
            Some("bitwise")
        }
        _ => None,
    }
}
