//! Functions used as a value without being called by name: `let f = work;`,
//! `[work]`, a tail expression `work`. rustc counts each as a use.
//!
//! Kept apart from the call set because the readers differ. DRY-002 asks "is
//! this used at all", and a value is a use. TQ-003 asks "does production call
//! it, and no test", and follows calls from the tests to find out — a path a
//! function in a `static` table is not on, so counting the table as a call
//! would report a function every test runs through it.
//!
//! A bare path is usually a *local*, so the walk keeps the names in scope and
//! records only what is left over. Taking a local for a function hides a dead
//! one; taking a function for a local reports one in use.

use std::collections::HashSet;

use syn::visit::Visit;

use super::call_targets::record_expr_path;
use super::macro_input::{macro_input, MacroInput};
use super::macro_reach::collect_macro_bodies;
use super::split_names::{collect_split, test_scoped_visits, SplitCollector, SplitNames};
use super::use_bindings::collect_declared_names;

/// Every path in value position that no local explains, split by context.
/// Trivial: creates the visitor and delegates.
pub(crate) fn collect_value_uses(
    parsed: &[(String, String, syn::File)],
    cfg_test_files: &HashSet<String>,
) -> SplitNames {
    let mut collector = ValueUseCollector {
        modules: collect_declared_names(parsed).modules,
        own_macros: collect_macro_bodies(parsed).into_keys().collect(),
        ..Default::default()
    };
    collect_split(parsed, cfg_test_files, &mut collector)
}

#[derive(Default)]
struct ValueUseCollector {
    names: SplitNames,
    /// The workspace's module names, for the head rule — see `heads_of`.
    modules: HashSet<String>,
    /// The `macro_rules!` the workspace defines — see `macro_input`.
    own_macros: HashSet<String>,
    /// The locals in scope, innermost last.
    locals: Vec<String>,
}

impl SplitCollector for ValueUseCollector {
    fn names(&mut self) -> &mut SplitNames {
        &mut self.names
    }
}

impl ValueUseCollector {
    /// Run `inner`, then forget the locals it bound.
    /// Operation: stack mark and truncate around the closure.
    fn scoped(&mut self, inner: impl FnOnce(&mut Self)) {
        let outer = self.locals.len();
        inner(self);
        self.locals.truncate(outer);
    }

    /// Run `inner` for an item: it sees none of the locals around it.
    /// Operation: stack swap around the closure.
    fn in_own_scope(&mut self, inner: impl FnOnce(&mut Self)) {
        let outer = std::mem::take(&mut self.locals);
        inner(self);
        self.locals = outer;
    }
}

impl<'ast> Visit<'ast> for ValueUseCollector {
    test_scoped_visits!();

    fn visit_expr_path(&mut self, node: &'ast syn::ExprPath) {
        let is_local = node
            .path
            .get_ident()
            .is_some_and(|ident| self.locals.iter().any(|local| ident == local));
        if !is_local {
            record_expr_path(&mut self.names, &self.modules, &node.path);
        }
    }

    fn visit_pat_ident(&mut self, node: &'ast syn::PatIdent) {
        self.locals.push(node.ident.to_string());
        syn::visit::visit_pat_ident(self, node);
    }

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.in_own_scope(|v| syn::visit::visit_item_fn(v, node));
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        self.in_own_scope(|v| syn::visit::visit_impl_item_fn(v, node));
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        self.in_own_scope(|v| syn::visit::visit_trait_item_fn(v, node));
    }

    /// Reached for an `extern` block only, whose parameters name nothing.
    fn visit_foreign_item_fn(&mut self, node: &'ast syn::ForeignItemFn) {
        self.in_own_scope(|v| syn::visit::visit_foreign_item_fn(v, node));
    }

    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        self.in_own_scope(|v| syn::visit::visit_item_mod(v, node));
    }

    /// Written out because `test_scoped_visits!` leaves it out.
    fn visit_field(&mut self, node: &'ast syn::Field) {
        let previous = self.names.enter(&node.attrs);
        syn::visit::visit_field(self, node);
        self.names.leave(previous);
    }

    fn visit_block(&mut self, node: &'ast syn::Block) {
        self.scoped(|v| syn::visit::visit_block(v, node));
    }

    fn visit_expr_closure(&mut self, node: &'ast syn::ExprClosure) {
        self.scoped(|v| syn::visit::visit_expr_closure(v, node));
    }

    /// The initialiser and the `else` run before the pattern binds.
    fn visit_local(&mut self, node: &'ast syn::Local) {
        if let Some(init) = &node.init {
            syn::visit::visit_local_init(self, init);
        }
        self.visit_pat(&node.pat);
    }

    /// `if let Some(x) = value`: `value` does not see `x`.
    fn visit_expr_let(&mut self, node: &'ast syn::ExprLet) {
        self.visit_expr(&node.expr);
        self.visit_pat(&node.pat);
    }

    /// What the condition binds holds for the branch it guards, not the `else`.
    fn visit_expr_if(&mut self, node: &'ast syn::ExprIf) {
        self.scoped(|v| {
            v.visit_expr(&node.cond);
            v.visit_block(&node.then_branch);
        });
        if let Some((_, otherwise)) = &node.else_branch {
            self.visit_expr(otherwise);
        }
    }

    fn visit_expr_while(&mut self, node: &'ast syn::ExprWhile) {
        self.scoped(|v| syn::visit::visit_expr_while(v, node));
    }

    fn visit_expr_for_loop(&mut self, node: &'ast syn::ExprForLoop) {
        self.visit_expr(&node.expr);
        self.scoped(|v| {
            v.visit_pat(&node.pat);
            v.visit_block(&node.body);
        });
    }

    fn visit_expr_match(&mut self, node: &'ast syn::ExprMatch) {
        self.visit_expr(&node.expr);
        node.arms
            .iter()
            .for_each(|arm| self.scoped(|v| v.visit_arm(arm)));
    }

    /// What is assigned to is a place, never a function — and in a macro it is
    /// often a mere name: `println!("{n}", n = x)`, `info!(user.id = 3)`.
    fn visit_expr_assign(&mut self, node: &'ast syn::ExprAssign) {
        if !is_named_place(&node.left) {
            self.visit_expr(&node.left);
        }
        self.visit_expr(&node.right);
    }

    /// A path inside an expression the macro receives is as real as anywhere;
    /// what a bare name is worth, `macro_input` decides.
    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        match macro_input(node, &self.own_macros) {
            MacroInput::Arguments { exprs, bare_counts } => self.scoped(|v| {
                exprs
                    .iter()
                    .filter(|expr| bare_counts || !matches!(expr, syn::Expr::Path(_)))
                    .for_each(|expr| v.visit_expr(expr));
            }),
            MacroInput::Block(block) => self.visit_block(&block),
            MacroInput::Match(matched) => self.visit_expr_match(&matched),
            MacroInput::Names(names) => names
                .into_iter()
                .filter(|name| !self.locals.iter().any(|local| name == local))
                .for_each(|name| self.names.record_head(name.to_string())),
        }
    }
}

/// Whether this is a name or a field of one: `x`, `x.y.z`.
/// Operation: walk down the field accesses.
fn is_named_place(expr: &syn::Expr) -> bool {
    let mut place = expr;
    while let syn::Expr::Field(field) = place {
        place = &field.base;
    }
    matches!(place, syn::Expr::Path(_))
}
