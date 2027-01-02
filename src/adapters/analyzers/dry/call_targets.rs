//! Which functions the code uses: the calls, and the functions used as a value
//! without being called by name (`let f = work;`, `[work]`).
//!
//! One walk fills the three sets of `FunctionUses`.

use std::collections::HashSet;
use std::rc::Rc;

use syn::visit::Visit;

use super::attribute_refs::attribute_refs;
use super::body_uses::{BodyRecord, Sets};
use super::call_kinds::signature_owners;
use super::call_rings::ByFunction;
use super::components::Components;
use super::expr_shape::{bare_expr_path, is_named_place};
use super::locals::{injected_fixtures, Locals, Named};
use super::macro_definitions::Definition;
use super::macro_input::{is_std_macro, Surroundings};
use super::own_macros::OwnMacros;
use super::path_uses::Position;
use super::split_names::{test_scoped_visits, SplitNames};
use super::use_bindings::{self, DeclaredNames};
use crate::adapters::shared::{cfg_test, declared_function::CallForm, macro_tokens, use_tree};

/// AST visitor that collects every use of a function.
#[derive(Default)]
pub(super) struct CallTargetCollector {
    /// The calls; its context switch is the one that counts.
    pub(super) names: SplitNames,
    pub(super) values: SplitNames,
    pub(super) possible: SplitNames,
    /// See `Sets::handed`.
    pub(super) handed: SplitNames,
    pub(super) locals: Locals,
    pub(super) surroundings: Surroundings,
    pub(super) file: String,
    /// The bodies walked so far.
    pub(super) bodies: Vec<BodyRecord>,
    /// Inside a body, which a function declared there is part of.
    pub(super) in_body: bool,
    /// Inside a test's own body, whose `const`s stay part of it (see
    /// `of_one_value`).
    pub(super) in_a_test: bool,
    /// What each function uses — see `of_function`.
    pub(super) by_function: ByFunction,
    /// The `macro_rules!` definitions walked so far.
    pub(super) definitions: Vec<Definition>,
    /// Inside a body: the sets of the bodies declared in it, added to the
    /// rest when the outermost ends.
    pub(super) nested: Option<Vec<Sets>>,
    /// What functions declared in a test's body use (see `on_its_own`), and
    /// what a helper of `helper_files` uses: a test reaches it only by calling
    /// it.
    pub(super) inside_tests: Sets,
    /// What the functions of test code that are no test use, outside any
    /// other body: a use, but a start for TQ-003 only where something unseen
    /// may run the function (see `test_function_node`).
    pub(super) test_functions: Sets,
    /// The files of `[tests] helper_paths`: test code to the names, but no
    /// test, so their functions are nodes of their own (see `of_function`).
    pub(super) helper_files: HashSet<String>,
    /// Whether the file walked is one of them.
    pub(super) in_helper: bool,
    /// The types the current body names.
    pub(super) types: HashSet<String>,
    /// What the current body leads to for the call graph alone — see
    /// `implicit_uses`.
    pub(super) leads: HashSet<String>,
    /// The nodes of the types that lead to the `impl` block being walked.
    pub(super) implementing: Vec<String>,
    pub(super) own_macros: OwnMacros,
    /// The workspace's module names, for the head rule — see `heads_of` — and
    /// which paths lead out of it.
    pub(super) declared: Rc<DeclaredNames>,
    /// What a type path may name — see `name_type`.
    pub(super) components: Components,
}

impl CallTargetCollector {
    /// Walk a binding that its attributes may take out of some builds.
    /// Operation: stack mark around the closure.
    fn binding(&mut self, attrs: &[syn::Attribute], inner: impl FnOnce(&mut Self)) {
        let before = self.locals.depth();
        inner(self);
        self.locals.bound_under(attrs, before);
    }

    /// Run `inner`, then forget the locals it bound.
    /// Operation: stack mark and truncate around the closure.
    pub(super) fn scoped(&mut self, inner: impl FnOnce(&mut Self)) {
        let outer = self.locals.depth();
        inner(self);
        self.locals.leave(outer);
    }

    /// Run `inner` for an item: it sees none of the variables around it, only
    /// the functions and imports of the blocks around it.
    /// Operation: stack swap around the closure.
    fn in_own_scope(&mut self, inner: impl FnOnce(&mut Self)) {
        let items = self.locals.items();
        let outer = std::mem::replace(&mut self.locals, items);
        inner(self);
        self.locals = outer;
    }
}

impl<'ast> Visit<'ast> for CallTargetCollector {
    test_scoped_visits!();

    /// Every path that names a value, calls included: those are in `calls` too.
    fn visit_expr_path(&mut self, node: &'ast syn::ExprPath) {
        self.record_expr(node, Position::Value);
        self.mention_type(&node.path, false);
        syn::visit::visit_expr_path(self, node);
    }

    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        let callee = bare_expr_path(&node.func).into_iter();
        callee.for_each(|path| self.record_expr(path, Position::Call));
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
        self.locals.bind(
            syn::ext::IdentExt::unraw(&node.ident).to_string(),
            self.names.in_test,
            Named::Local,
        );
        syn::visit::visit_pat_ident(self, node);
    }

    fn visit_type_path(&mut self, node: &'ast syn::TypePath) {
        self.name_type(&node.path);
        syn::visit::visit_type_path(self, node);
    }

    fn visit_type_trait_object(&mut self, node: &'ast syn::TypeTraitObject) {
        for bound in &node.bounds {
            if let syn::TypeParamBound::Trait(bound) = bound {
                self.mention_type(&bound.path, true);
            }
        }
        syn::visit::visit_type_trait_object(self, node);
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
        self.of_one_fn(node, |v| {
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
        if !is_std_macro(&node.mac.path, &self.own_macros.names) {
            self.locals.after_macro(&node.mac, self.names.in_test);
        }
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        let walk = |v: &mut Self| v.in_own_scope(|v| syn::visit::visit_impl_item_fn(v, node));
        let (name, form) = (&node.sig.ident, CallForm::of_item(&node.sig));
        self.of_function(name, |v| v.of_impl_item(name, form, walk));
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        self.scoped(|v| {
            v.locals.enter_impl(node);
            v.of_one_impl(node);
        });
    }

    /// Where there is a value of the type, there are its fields.
    fn visit_item_struct(&mut self, node: &'ast syn::ItemStruct) {
        self.of_one_type(&node.ident, |v| syn::visit::visit_item_struct(v, node));
    }

    fn visit_item_type(&mut self, node: &'ast syn::ItemType) {
        self.of_one_type(&node.ident, |v| syn::visit::visit_item_type(v, node));
        self.lead_to_alias(node);
    }

    fn visit_item_enum(&mut self, node: &'ast syn::ItemEnum) {
        self.record_routes(node);
        self.of_one_type(&node.ident, |v| syn::visit::visit_item_enum(v, node));
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        self.by_function.share_with(node);
        let walk = |v: &mut Self| v.in_own_scope(|v| syn::visit::visit_trait_item_fn(v, node));
        let at = node.sig.ident.span().start();
        self.of_one_function(signature_owners(&node.sig), (at.line, at.column), walk);
    }

    /// Whoever names a `static` or a `const` uses what initialises it. A
    /// `static` the linker keeps (`#[used]`, `#[no_mangle]`, a global
    /// allocator) is used by being compiled, in test code too: a constructor
    /// table runs what it holds.
    fn visit_item_static(&mut self, node: &'ast syn::ItemStatic) {
        let mut owners = vec![node.ident.to_string()];
        // Also in a body (`const _: () = { #[used] static … }`).
        if self.names.in_test && super::allow_scope::is_export_root(&node.attrs) {
            owners.push(super::body_uses::TEST_CODE.to_string());
        }
        self.of_one_value(owners, |v| {
            v.in_own_scope(|v| syn::visit::visit_item_static(v, node));
        });
    }

    fn visit_item_const(&mut self, node: &'ast syn::ItemConst) {
        let walk = |v: &mut Self| v.in_own_scope(|v| syn::visit::visit_item_const(v, node));
        self.of_one_value(vec![node.ident.to_string()], walk);
    }

    fn visit_impl_item_const(&mut self, node: &'ast syn::ImplItemConst) {
        self.of_associated(&node.ident, |v| syn::visit::visit_impl_item_const(v, node));
    }

    /// `type Err = E;` leads to `E`, whose `From` a `?` runs.
    fn visit_impl_item_type(&mut self, node: &'ast syn::ImplItemType) {
        self.of_associated(&node.ident, |v| syn::visit::visit_impl_item_type(v, node));
    }

    fn visit_trait_item_const(&mut self, node: &'ast syn::TraitItemConst) {
        let walk = |v: &mut Self| syn::visit::visit_trait_item_const(v, node);
        self.of_one_value(vec![node.ident.to_string()], walk);
    }

    /// `lazy_static! { static ref CELL: u8 = work(); }`, or a definition,
    /// whose body runs where it is invoked.
    fn visit_item_macro(&mut self, node: &'ast syn::ItemMacro) {
        // A body sees the locals declared before it, unlike other items.
        let walk = |v: &mut Self| syn::visit::visit_item_macro(v, node);
        match &node.ident {
            Some(name) => self.of_one_definition(node, name, walk),
            None => self.of_item_macro(&node.mac, walk),
        }
    }

    fn visit_impl_item_macro(&mut self, node: &'ast syn::ImplItemMacro) {
        self.of_item_macro(&node.mac, |v| syn::visit::visit_impl_item_macro(v, node));
    }

    fn visit_trait_item_macro(&mut self, node: &'ast syn::TraitItemMacro) {
        self.of_item_macro(&node.mac, |v| syn::visit::visit_trait_item_macro(v, node));
    }

    /// Reached for an `extern` block only, whose parameters name nothing.
    fn visit_foreign_item_fn(&mut self, node: &'ast syn::ForeignItemFn) {
        self.in_own_scope(|v| syn::visit::visit_foreign_item_fn(v, node));
    }

    /// A module sees nothing of the body around it but its own functions.
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        let items = node.content.as_ref().map_or(&[][..], |(_, items)| items);
        let own = self.locals.of_module(items);
        let outer = std::mem::replace(&mut self.locals, own);
        syn::visit::visit_item_mod(self, node);
        self.locals = outer;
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
        self.record_own_macro(node);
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
