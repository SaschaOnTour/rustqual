//! Which functions the code uses: the calls, and the functions used as a value
//! without being called by name (`let f = work;`, `[work]`).
//!
//! One walk fills the three sets of `FunctionUses`.

use std::collections::HashSet;

use syn::visit::Visit;

use super::attribute_refs::attribute_refs;
use super::expr_shape::{bare_path, is_named_place};
use super::function_uses::FunctionUses;
use super::locals::{injected_fixtures, Locals, Named};
use super::macro_input::{macro_input, MacroInput, Surroundings};
use super::split_names::{collect_split, test_scoped_visits, SplitCollector, SplitNames};
use super::use_bindings::{self, collect_declared_names, leaf_head};
use crate::adapters::shared::{macro_params, macro_tokens, use_tree};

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
        modules: collect_declared_names(parsed).modules,
        ..Default::default()
    };
    FunctionUses {
        calls: collect_split(parsed, cfg_test_files, &mut collector),
        values: collector.values,
        possible: collector.possible,
    }
}

/// Where in an expression a path stands.
#[derive(Clone, Copy)]
enum Position {
    Call,
    /// Called on a receiver: no local can be meant.
    Method,
    Value,
}

/// AST visitor that collects every use of a function.
#[derive(Default)]
struct CallTargetCollector {
    /// The calls; its context switch is the one that counts.
    names: SplitNames,
    values: SplitNames,
    possible: SplitNames,
    locals: Locals,
    surroundings: Surroundings,
    /// What each `macro_rules!` macro's body names. A test that invokes a macro
    /// runs whatever the definition names, and that edge is invisible to a
    /// walker that does not expand macros.
    macro_reach: super::macro_reach::MacroReach,
    /// Macros that call through a metavariable, and which argument positions
    /// they apply — see `macro_reach::call_through_macros`. At an invocation of
    /// one of these, the argument at a called position is the function that
    /// really runs, and it arrives as a bare ident no token walk can recognise
    /// as a call.
    call_through: macro_params::CalledPositions,
    /// The `macro_rules!` the workspace defines — see `macro_input`.
    own_macros: HashSet<String>,
    /// The workspace's module names, for the head rule — see `heads_of`.
    modules: HashSet<String>,
}

impl SplitCollector for CallTargetCollector {
    fn names(&mut self) -> &mut SplitNames {
        &mut self.names
    }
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
    /// What `path` stands for. Generated code does not see the locals around
    /// the quotation, and no local is meant by a method.
    /// Operation: exemptions, own call in the closure.
    fn named(&self, path: &syn::Path, position: Position) -> Named {
        let quoted = self.surroundings == Surroundings::Quoted;
        if quoted || matches!(position, Position::Method) {
            return Named::Function;
        }
        let lookup = |name: &syn::Ident| self.locals.lookup(&name.to_string(), self.names.in_test);
        path.get_ident().map_or(Named::Function, lookup)
    }

    /// Record a path unless it is a local, in the set its position and
    /// surroundings call for.
    /// Operation: set choice, own calls in the operands.
    fn record(&mut self, path: &syn::Path, position: Position) {
        let in_test = self.names.in_test;
        let target = match (self.named(path, position), self.surroundings, position) {
            (Named::Local, _, _) | (_, Surroundings::Quoted, Position::Value) => return,
            (Named::Unclear, _, _)
            | (_, Surroundings::MacroSyntax | Surroundings::Quoted, _)
            | (_, Surroundings::Macro, Position::Value) => &mut self.possible,
            (_, Surroundings::Code, Position::Value) => &mut self.values,
            (_, _, Position::Call | Position::Method) => &mut self.names,
        };
        target.in_test = in_test;
        record_expr_path(target, &self.modules, path);
    }

    /// Names in call or construction position in a macro's tokens: calls the
    /// structured walk misses where they do not parse, and components in struct
    /// syntax (`Component { .. }`). Possible uses only: where the walk read it
    /// all, a name it did not record is a local or a declaration; inside a
    /// quotation; and for a local's name, where `len(` may be `x.len(`.
    /// Operation: set choice per name, own calls in closures.
    fn harvest_calls(&mut self, node: &syn::Macro, is_read: bool) {
        let in_test = self.names.in_test;
        self.possible.in_test = in_test;
        let quoted = self.surroundings == Surroundings::Quoted || macro_tokens::only_quotes(node);
        let possible = is_read || quoted;
        macro_tokens::idents_in_call_position(&node.tokens).for_each(|name| {
            if possible || self.locals.lookup(&name, in_test) != Named::Function {
                self.possible.record_head(name);
            } else {
                self.names.record_head(name);
            }
        });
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
            self.record(path, Position::Call);
        }
    }

    /// Run `inner`, then forget the locals it bound.
    /// Operation: stack mark and truncate around the closure.
    fn scoped(&mut self, inner: impl FnOnce(&mut Self)) {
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

    /// Walk what a macro receives as the syntax it is. Whether all of it could
    /// be read as Rust.
    /// Operation: surroundings switch around the walk, own calls in the arms.
    fn walk_macro_input(&mut self, node: &syn::Macro) -> bool {
        let outer = self.surroundings;
        let input = macro_input(node, &self.own_macros);
        self.surroundings = outer.inside(node, &input);
        match &input {
            MacroInput::Arguments(exprs) | MacroInput::Pieces(exprs) => {
                self.scoped(|v| exprs.iter().for_each(|expr| v.visit_expr(expr)));
            }
            MacroInput::Block(block) => self.visit_block(block),
            MacroInput::Match(matched) => self.visit_expr_match(matched),
        }
        self.surroundings = outer;
        !matches!(input, MacroInput::Pieces(_))
    }

    /// A macro invoked from a test runs what its definition names, so those
    /// names are test-reached. Only from test context: the same generosity on
    /// the production side would hide dead code, whereas here it can only
    /// suppress a finding.
    /// Operation: lookup + bulk insert, no own calls.
    fn reach_through_macro(&mut self, node: &syn::Macro) {
        if !self.names.in_test {
            return;
        }
        let reached = node
            .path
            .segments
            .last()
            .and_then(|s| self.macro_reach.get(&s.ident.to_string()))
            .cloned()
            .unwrap_or_default();
        self.names.refs.tests.extend(reached.iter().cloned());
        self.names.heads.tests.extend(reached);
    }

    /// At an invocation of a call-through macro, the arguments at the positions
    /// it applies are possible callees — each arrives as a bare name, with
    /// nothing syntactic to mark it as a call. Only those positions: `step!`
    /// applying its first argument says nothing about the second, and taking
    /// every identifier made a plainly dead function look called. When the
    /// target's matcher does not admit positions the coarse form remains, which
    /// suppresses a finding rather than inventing one. The consumer intersects
    /// the result against declared function names, and an ordinary `assert_eq!`
    /// never reaches here at all.
    /// Operation: membership check + bulk insert, no own calls.
    fn arguments_of_a_call_through(&mut self, node: &syn::Macro) {
        let invoked = node.path.segments.last().map(|s| s.ident.to_string());
        let Some(positions) = invoked.and_then(|name| self.call_through.get(&name).cloned()) else {
            return;
        };
        let idents: Vec<String> = macro_params::called_arguments(&node.tokens, &positions)
            .iter()
            .flat_map(macro_tokens::all_idents)
            .collect();
        idents.into_iter().for_each(|id| self.names.record_head(id));
    }
}

impl<'ast> Visit<'ast> for CallTargetCollector {
    test_scoped_visits!();

    /// Every path that names a value, calls included: those are in `calls` too.
    fn visit_expr_path(&mut self, node: &'ast syn::ExprPath) {
        self.record(&node.path, Position::Value);
        syn::visit::visit_expr_path(self, node);
    }

    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if let syn::Expr::Path(callee) = &*node.func {
            self.record(&callee.path, Position::Call);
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
        node.fields
            .iter()
            .for_each(|field| self.record_handed_on(&field.expr));
        syn::visit::visit_expr_struct(self, node);
    }

    fn visit_pat_ident(&mut self, node: &'ast syn::PatIdent) {
        self.locals
            .bind(node.ident.to_string(), self.names.in_test, Named::Local);
        syn::visit::visit_pat_ident(self, node);
    }

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.possible.in_test = true;
        let fixtures = injected_fixtures(node).into_iter();
        fixtures.for_each(|name| self.possible.record_head(name));
        self.in_own_scope(|v| syn::visit::visit_item_fn(v, node));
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
        self.locals.after_macro(&node.mac, self.names.in_test);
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
        let named = attribute_refs(node);
        self.possible.in_test = self.names.in_test;
        let called = named.called.into_iter();
        called.for_each(|name| self.possible.record_head(name));
        let outer = std::mem::replace(&mut self.surroundings, Surroundings::MacroSyntax);
        self.in_own_scope(|v| named.values.iter().for_each(|expr| v.visit_expr(expr)));
        self.surroundings = outer;
        syn::visit::visit_attribute(self, node);
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        // `cfg!(unix)` names a configuration option, never a function.
        if node.path.segments.last().is_some_and(|s| s.ident == "cfg") {
            return;
        }
        let is_read = self.walk_macro_input(node);
        self.harvest_calls(node, is_read);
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
