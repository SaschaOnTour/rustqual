//! Which functions the code uses: the calls, and the functions used as a value
//! without being called by name (`let f = work;`, `[work]`).
//!
//! One walk fills the three sets of `FunctionUses`.

use std::collections::HashSet;

use syn::visit::Visit;

use super::attribute_refs::attribute_refs;
use super::components::{collect_components, Components};
use super::expr_shape::{bare_path, is_named_place};
use super::function_uses::FunctionUses;
use super::locals::{injected_fixtures, Locals, Named};
use super::macro_input::{is_std_macro, Surroundings};
use super::split_names::{collect_split, test_scoped_visits, SplitNames};
use super::test_uses::{Sets, TestRecord};
use super::use_bindings::{self, collect_declared_names, leaf_head, DeclaredNames};
use crate::adapters::shared::{cfg_test, macro_params, macro_tokens, use_tree};

/// Collect every use of a function from all parsed files, separated into
/// production and test contexts.
/// Integration: pre-passes, then the walk.
pub(crate) fn collect_function_uses(
    parsed: &[(String, String, syn::File)],
    cfg_test_files: &HashSet<String>,
) -> FunctionUses {
    // One walk over the macro definitions, three questions about them.
    let bodies = super::macro_reach::collect_macro_bodies(parsed);
    let mut collector = CallTargetCollector {
        macro_reach: super::macro_reach::macro_reach_of(&bodies),
        call_through: super::macro_reach::call_through_macros(&bodies),
        own_macros: bodies.into_keys().collect(),
        declared: collect_declared_names(parsed),
        components: collect_components(parsed, cfg_test_files),
        ..Default::default()
    };
    FunctionUses {
        calls: collect_split(parsed, cfg_test_files, &mut collector),
        values: collector.values,
        possible: collector.possible,
        tests: collector.tests,
        enums: collector.declared.enums,
    }
}

/// Where in an expression a path stands.
#[derive(Clone, Copy)]
enum Position {
    Call,
    /// An argument or a field value: whoever receives it is there to call it.
    HandedOn,
    /// Called on a receiver: no local can be meant.
    Method,
    Value,
}

/// AST visitor that collects every use of a function.
#[derive(Default)]
pub(super) struct CallTargetCollector {
    /// The calls; its context switch is the one that counts.
    pub(super) names: SplitNames,
    pub(super) values: SplitNames,
    pub(super) possible: SplitNames,
    pub(super) locals: Locals,
    pub(super) surroundings: Surroundings,
    pub(super) file: String,
    /// The tests walked so far, and the types the current one names.
    pub(super) tests: Vec<TestRecord>,
    /// Inside a test: the sets of the tests nested in it, added to the rest
    /// when the outermost ends.
    pub(super) nested: Option<Vec<Sets>>,
    pub(super) types: HashSet<String>,
    /// What each `macro_rules!` macro's body names. A test that invokes a macro
    /// runs whatever the definition names, and that edge is invisible to a
    /// walker that does not expand macros.
    pub(super) macro_reach: super::macro_reach::MacroReach,
    /// Macros that call through a metavariable, and which argument positions
    /// they apply — see `macro_reach::call_through_macros`. At an invocation of
    /// one of these, the argument at a called position is the function that
    /// really runs, and it arrives as a bare ident no token walk can recognise
    /// as a call.
    pub(super) call_through: macro_params::CalledPositions,
    /// The `macro_rules!` the workspace defines — see `macro_input`.
    pub(super) own_macros: HashSet<String>,
    /// The workspace's module names, for the head rule — see `heads_of` — and
    /// which paths lead out of it.
    pub(super) declared: DeclaredNames,
    /// What a type path may name — see `name_type`.
    pub(super) components: Components,
}

/// Put a path into `names`: the last segment, the qualified `Type::method` form
/// with it, and — when a `use` can be behind that last segment — as a head (see
/// `leaf_head`) that drives the implications. The qualifier is never recorded:
/// it is a module or a type, not a function.
/// Operation: segment shape, a few inserts, own call in the operand.
fn record_expr_path(names: &mut SplitNames, modules: &HashSet<String>, path: &syn::Path) {
    let segments: Vec<_> = path.segments.iter().map(|s| s.ident.to_string()).collect();
    let Some(last) = segments.last() else {
        return;
    };
    names.target().insert(last.clone());
    if let Some(qualifier) = segments.len().checked_sub(2).map(|i| &segments[i]) {
        names.target().insert(format!("{qualifier}::{last}"));
    }
    if let Some(head) = leaf_head(&segments, modules) {
        names.record_head(head.clone());
    }
}

impl CallTargetCollector {
    /// What a bare name stands for. Generated code does not see the locals
    /// around the quotation.
    /// Operation: exemption + lookup, own call in the closure.
    pub(super) fn named_bare(&self, name: &str) -> Named {
        let lookup = || self.locals.lookup(name, self.names.in_test);
        if self.surroundings.is_quotation() {
            Named::Function
        } else {
            lookup()
        }
    }

    /// What `path` stands for. No local is meant by a method. A path through a
    /// module of the standard library ends at a function of its own; one
    /// through a trait (`std::io::Read::read`) may run the workspace's.
    /// Operation: exemptions, own calls in closures.
    fn named(&self, path: &syn::Path, position: Position) -> Named {
        if matches!(position, Position::Method) {
            return Named::Function;
        }
        let lookup = |name: &syn::Ident| self.named_bare(&name.to_string());
        let in_std = || self.declared.leads_to_std(path);
        let through_type = || {
            let qualifier = path.segments.iter().rev().nth(1);
            qualifier.is_some_and(|name| macro_tokens::is_component_name(&name.ident))
        };
        match path.get_ident() {
            Some(name) => lookup(name),
            None if !in_std() => Named::Function,
            None if through_type() => Named::Unclear,
            None => Named::Local,
        }
    }

    /// Record a path unless it names no function of the workspace, in the set
    /// its position and surroundings call for.
    /// Operation: set choice, own calls in the operands.
    fn record(&mut self, path: &syn::Path, position: Position) {
        let in_test = self.names.in_test;
        let target = match (self.named(path, position), self.surroundings, position) {
            (Named::Local, _, _) => return,
            (_, around, Position::Value) if around.is_quotation() => return,
            (Named::Unclear, _, _)
            | (_, Surroundings::Attribute | Surroundings::Quoted | Surroundings::Spelled, _)
            | (_, Surroundings::MacroSyntax, Position::HandedOn)
            | (_, Surroundings::Macro | Surroundings::MacroSyntax, Position::Value) => {
                &mut self.possible
            }
            (_, Surroundings::Code, Position::Value) => &mut self.values,
            (_, _, Position::Call | Position::HandedOn | Position::Method) => &mut self.names,
        };
        target.in_test = in_test;
        record_expr_path(target, &self.declared.modules, path);
    }

    /// Walk a binding that its attributes may take out of some builds.
    /// Operation: stack mark around the closure.
    fn binding(&mut self, attrs: &[syn::Attribute], inner: impl FnOnce(&mut Self)) {
        let before = self.locals.depth();
        inner(self);
        self.locals.bound_under(attrs, before);
    }

    /// A function handed on — as an argument (`.for_each(some_fn)`) or a field
    /// value — counts as called: whoever receives it is there to call it.
    /// Operation: unwrapping, own call in the closure.
    fn record_handed_on(&mut self, expr: &syn::Expr) {
        if let Some(path) = bare_path(expr) {
            self.record(path, Position::HandedOn);
        }
    }

    /// Run `inner`, then forget the locals it bound.
    /// Operation: stack mark and truncate around the closure.
    pub(super) fn scoped(&mut self, inner: impl FnOnce(&mut Self)) {
        let outer = self.locals.depth();
        inner(self);
        self.locals.leave(outer);
    }

    /// Run `inner` for an item: it sees none of the locals around it.
    /// Operation: stack swap around the closure.
    fn in_own_scope(&mut self, inner: impl FnOnce(&mut Self)) {
        let outer = std::mem::take(&mut self.locals);
        inner(self);
        self.locals = outer;
    }
}

impl<'ast> Visit<'ast> for CallTargetCollector {
    test_scoped_visits!();

    /// Every path that names a value, calls included: those are in `calls` too.
    fn visit_expr_path(&mut self, node: &'ast syn::ExprPath) {
        self.record(&node.path, Position::Value);
        self.mention_type(&node.path, false);
        syn::visit::visit_expr_path(self, node);
    }

    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if let Some(callee) = bare_path(&node.func) {
            self.record(callee, Position::Call);
        }
        node.args.iter().for_each(|arg| self.record_handed_on(arg));
        syn::visit::visit_expr_call(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        self.record(&node.method.clone().into(), Position::Method);
        node.args.iter().for_each(|arg| self.record_handed_on(arg));
        syn::visit::visit_expr_method_call(self, node);
    }

    fn visit_expr_struct(&mut self, node: &'ast syn::ExprStruct) {
        self.mention_type(&node.path, true);
        // `rsx! { Component { .. } }` renders the function `Component`. In
        // plain Rust the same is a struct literal.
        let name = node.path.segments.last();
        let renders = name.is_some_and(|name| macro_tokens::is_component_name(&name.ident));
        if renders && self.surroundings != Surroundings::Code {
            self.record(&node.path, Position::Call);
        }
        for field in &node.fields {
            let previous = self.names.enter(&field.attrs);
            self.record_handed_on(&field.expr);
            self.names.leave(previous);
        }
        syn::visit::visit_expr_struct(self, node);
    }

    fn visit_pat_ident(&mut self, node: &'ast syn::PatIdent) {
        self.locals
            .bind(node.ident.to_string(), self.names.in_test, Named::Local);
        syn::visit::visit_pat_ident(self, node);
    }

    fn visit_type_path(&mut self, node: &'ast syn::TypePath) {
        self.name_type(&node.path);
        syn::visit::visit_type_path(self, node);
    }

    fn visit_pat_struct(&mut self, node: &'ast syn::PatStruct) {
        self.mention_type(&node.path, true);
        syn::visit::visit_pat_struct(self, node);
    }

    fn visit_pat_tuple_struct(&mut self, node: &'ast syn::PatTupleStruct) {
        self.mention_type(&node.path, true);
        syn::visit::visit_pat_tuple_struct(self, node);
    }

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.record_component_renames(node);
        self.of_one_test(node, |v| {
            v.possible.in_test = true;
            let fixtures = injected_fixtures(node).into_iter();
            fixtures.for_each(|name| v.possible.record_head(name));
            v.in_own_scope(|v| syn::visit::visit_item_fn(v, node));
        });
    }

    fn visit_fn_arg(&mut self, node: &'ast syn::FnArg) {
        let attrs = match node {
            syn::FnArg::Typed(param) => &param.attrs,
            syn::FnArg::Receiver(receiver) => &receiver.attrs,
        };
        self.binding(attrs, |v| syn::visit::visit_fn_arg(v, node));
    }

    fn visit_stmt_macro(&mut self, node: &'ast syn::StmtMacro) {
        syn::visit::visit_stmt_macro(self, node);
        if !is_std_macro(&node.mac.path, &self.own_macros) {
            self.locals.after_macro(&node.mac, self.names.in_test);
        }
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

    fn visit_block(&mut self, node: &'ast syn::Block) {
        self.scoped(|v| {
            v.locals.enter_block(node);
            syn::visit::visit_block(v, node);
        });
    }

    fn visit_expr_closure(&mut self, node: &'ast syn::ExprClosure) {
        self.scoped(|v| syn::visit::visit_expr_closure(v, node));
    }

    /// The initialiser and the `else` run before the pattern binds.
    fn visit_local(&mut self, node: &'ast syn::Local) {
        if let Some(init) = &node.init {
            syn::visit::visit_local_init(self, init);
        }
        self.binding(&node.attrs, |v| v.visit_pat(&node.pat));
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

    /// Whoever reads an attribute may generate a call to what it names. A local
    /// around it is never meant.
    fn visit_attribute(&mut self, node: &'ast syn::Attribute) {
        let outer = std::mem::replace(&mut self.surroundings, Surroundings::Attribute);
        let previous = self.names.in_test;
        for (meta, in_test) in cfg_test::applied_metas(node) {
            self.names.in_test = previous || in_test;
            let named = attribute_refs(&meta);
            self.in_own_scope(|v| {
                let called = named.called.into_iter();
                called.for_each(|name| v.record_spelled_call(name));
                named.values.iter().for_each(|expr| v.visit_expr(expr));
            });
        }
        self.names.in_test = previous;
        self.surroundings = outer;
        syn::visit::visit_attribute(self, node);
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        // `cfg!(unix)` names a configuration option, never a function.
        if node.path.segments.last().is_some_and(|s| s.ident == "cfg") {
            return;
        }
        self.walk_macro_input(node);
        self.arguments_of_a_call_through(node);
        self.reach_through_macro(node);
        // A `use` a `macro_rules!` transcriber generates binds a name like a
        // written one — see `use_bindings::generated_items`.
        self.names.record_use(use_bindings::generated_uses(node));
        syn::visit::visit_macro(self, node);
    }

    /// A `use` is exposure, not consumption. An import says where a name can be
    /// reached from, a `pub use` says where it can be reached from *outside*;
    /// neither is a call. Counting a re-export as usage hid dead items behind
    /// their own facade. Consumption through the exposed name is still seen —
    /// the call site records whatever name it calls, and what the `use` implies
    /// is kept, in this context, to be resolved after the walk
    /// (`ContextRefs::widen_by_implications`), so `use work as w; w()` still
    /// reaches `work`. A re-exported entry point the workspace really does not
    /// consume is what `// qual:api` is for.
    fn visit_item_use(&mut self, node: &'ast syn::ItemUse) {
        self.names.record_use(use_tree::leaves(&node.tree));
    }
}
