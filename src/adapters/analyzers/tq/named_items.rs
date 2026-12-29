//! Which items declared in a test body the test can run: those it names.
//!
//! A local function runs if the test calls it, hands it to a macro or calls
//! it from another local function it runs; a local type's inherent `impl`
//! runs if the test names the type. An item nothing names runs never, so
//! what it asserts is not the test's. A trait `impl` (a `Drop` needs no
//! call), a `const`, a `static` and a macro count with the test.

use std::collections::HashSet;

use syn::visit::Visit;

use crate::adapters::shared::macro_tokens::{all_idents, idents_in_call_position};

/// The names the test body mentions outside its items, plus those the items
/// it so reaches mention, to a fixpoint.
/// Operation: fixpoint over the local items, own calls in closures.
pub(super) fn reached_names(body: &syn::Block) -> HashSet<String> {
    let mention = |visit: &dyn Fn(&mut Mentions)| {
        let mut m = Mentions::default();
        visit(&mut m);
        m.names
    };
    let mut reached = mention(&|m| m.visit_block(body));
    let mut items = LocalItems::default();
    items.visit_block(body);
    let mut pending: Vec<&syn::Item> = items.found;
    loop {
        let (ready, rest): (Vec<&syn::Item>, Vec<&syn::Item>) = pending
            .into_iter()
            .partition(|item| item_name(item).is_some_and(|n| reached.contains(&n)));
        if ready.is_empty() {
            return reached;
        }
        ready.iter().for_each(|item| {
            reached.extend(mention(&|m| syn::visit::visit_item(m, item)));
        });
        pending = rest;
    }
}

/// The name an item is reached by: a function's, trait's or module's own,
/// an inherent `impl`'s type. `None` for what is part of the body around it
/// (`part_of_the_body`) or declares nothing that runs.
/// Operation: match on the item kind, own call.
pub(super) fn item_name(item: &syn::Item) -> Option<String> {
    if part_of_the_body(item) {
        return None;
    }
    match item {
        syn::Item::Fn(f) => Some(syn::ext::IdentExt::unraw(&f.sig.ident).to_string()),
        syn::Item::Trait(t) => Some(t.ident.to_string()),
        syn::Item::Mod(m) => Some(m.ident.to_string()),
        syn::Item::Impl(i) => match &*i.self_ty {
            syn::Type::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
            _ => None,
        },
        _ => None,
    }
}

/// Whether an item counts with the test around it, named or not, as it does
/// for the call graph (TQ-002): a `const`, a `static` or a macro is
/// evaluated there, a trait `impl` implements a trait (a `Drop` needs no
/// call). A local function nothing names never runs, whatever its name or
/// lint level: a test of nothing else asserts nothing at run time.
/// Operation: match on the item kind.
fn part_of_the_body(item: &syn::Item) -> bool {
    match item {
        syn::Item::Const(_) | syn::Item::Static(_) | syn::Item::Macro(_) => true,
        syn::Item::Impl(i) => i.trait_.is_some(),
        _ => false,
    }
}

/// Every identifier a node mentions, macro tokens included, nested items
/// reached by name left out. A local variable is no mention of an item of
/// its name: neither where it is bound nor where it is used, as far as its
/// binding reaches (`let`, a parameter, a `for`, `if let`, `match` arm and
/// closure binding).
struct Mentions {
    names: HashSet<String>,
    /// The variables bound in each enclosing scope, innermost last.
    bound: Vec<HashSet<String>>,
}

impl Default for Mentions {
    fn default() -> Self {
        Self {
            names: HashSet::new(),
            bound: vec![HashSet::new()],
        }
    }
}

impl Mentions {
    /// Whether `name` is a variable here.
    /// Operation: scope lookup.
    fn is_bound(&self, name: &str) -> bool {
        self.bound.iter().any(|scope| scope.contains(name))
    }

    /// Walk `inner` in a scope of its own.
    /// Operation: scope push and pop around the walk.
    fn scoped(&mut self, inner: impl FnOnce(&mut Self)) {
        self.bound.push(HashSet::new());
        inner(self);
        self.bound.pop();
    }
}

impl<'ast> Visit<'ast> for Mentions {
    /// An item reached by name is read once it is reached; one that is part
    /// of the body (a `const`, a `static`, a `macro_rules!`) is read with it.
    fn visit_item(&mut self, item: &'ast syn::Item) {
        if part_of_the_body(item) {
            syn::visit::visit_item(self, item);
        }
    }

    fn visit_ident(&mut self, ident: &'ast proc_macro2::Ident) {
        self.names.insert(ident.to_string());
    }

    /// A binding names a variable, no item.
    fn visit_pat_ident(&mut self, pat: &'ast syn::PatIdent) {
        if let Some(scope) = self.bound.last_mut() {
            scope.insert(syn::ext::IdentExt::unraw(&pat.ident).to_string());
        }
        if let Some((_, sub)) = &pat.subpat {
            self.visit_pat(sub);
        }
    }

    /// A path that is a variable here names no item.
    fn visit_expr_path(&mut self, path: &'ast syn::ExprPath) {
        let variable = path.qself.is_none()
            && path
                .path
                .get_ident()
                .is_some_and(|i| self.is_bound(&i.to_string()));
        if !variable {
            syn::visit::visit_expr_path(self, path);
        }
    }

    fn visit_block(&mut self, block: &'ast syn::Block) {
        self.scoped(|m| syn::visit::visit_block(m, block));
    }

    /// The value first: `let x = x;` reads the `x` outside.
    fn visit_local(&mut self, local: &'ast syn::Local) {
        if let Some(init) = &local.init {
            self.visit_expr(&init.expr);
            if let Some((_, diverge)) = &init.diverge {
                self.visit_expr(diverge);
            }
        }
        self.visit_pat(&local.pat);
    }

    fn visit_expr_closure(&mut self, closure: &'ast syn::ExprClosure) {
        self.scoped(|m| syn::visit::visit_expr_closure(m, closure));
    }

    fn visit_expr_for_loop(&mut self, for_loop: &'ast syn::ExprForLoop) {
        self.visit_expr(&for_loop.expr);
        self.scoped(|m| {
            m.visit_pat(&for_loop.pat);
            m.visit_block(&for_loop.body);
        });
    }

    fn visit_expr_if(&mut self, expr_if: &'ast syn::ExprIf) {
        self.scoped(|m| {
            m.visit_expr(&expr_if.cond);
            m.visit_block(&expr_if.then_branch);
        });
        if let Some((_, otherwise)) = &expr_if.else_branch {
            self.visit_expr(otherwise);
        }
    }

    fn visit_expr_while(&mut self, expr_while: &'ast syn::ExprWhile) {
        self.scoped(|m| syn::visit::visit_expr_while(m, expr_while));
    }

    fn visit_arm(&mut self, arm: &'ast syn::Arm) {
        self.scoped(|m| syn::visit::visit_arm(m, arm));
    }

    /// Tokens cannot tell a variable from an item: a name in call position
    /// counts always, any other one unless it is a variable here.
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        let called: HashSet<String> = idents_in_call_position(&mac.tokens).collect();
        let names = all_idents(&mac.tokens);
        let named: Vec<String> = names
            .filter(|name| called.contains(name) || !self.is_bound(name))
            .collect();
        self.names.extend(named);
        syn::visit::visit_macro(self, mac);
    }
}

/// The items declared in a body, at any depth.
#[derive(Default)]
struct LocalItems<'ast> {
    found: Vec<&'ast syn::Item>,
}

impl<'ast> Visit<'ast> for LocalItems<'ast> {
    fn visit_item(&mut self, item: &'ast syn::Item) {
        self.found.push(item);
        syn::visit::visit_item(self, item);
    }
}
