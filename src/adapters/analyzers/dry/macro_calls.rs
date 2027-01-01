//! The calls a macro invocation makes: those in what it receives, and those its
//! definition adds.

use proc_macro2::TokenStream;
use syn::visit::Visit;

use super::body_uses::invocation_of;
use super::call_targets::CallTargetCollector;
use super::locals::Named;
use super::macro_input::{is_own, macro_input, MacroInput, Surroundings};
use crate::adapters::shared::snake_renders::snake_renders;
use crate::adapters::shared::{macro_params, macro_tokens};

impl CallTargetCollector {
    /// Record a name the tokens show to be called. A local's name is no more
    /// than possible: `len(` may be `x.len(`.
    /// Operation: set choice, own call in the operand.
    pub(super) fn record_spelled_call(&mut self, name: String) {
        let meanings = self.here(name);
        for name in meanings.certain {
            self.record_spelled_name(name);
        }
        self.possible.in_test = self.names.in_test;
        for name in meanings.possible {
            self.possible.record_head(name);
        }
    }

    /// `record_spelled_call` of one name it may be.
    /// Operation: set choice, own call in the operand.
    fn record_spelled_name(&mut self, name: String) {
        let in_test = self.names.in_test;
        let is_call =
            !self.surroundings.is_generated() && self.named_bare(&name) == Named::Function;
        let target = if is_call {
            &mut self.names
        } else {
            &mut self.possible
        };
        target.in_test = in_test;
        target.record_head(name);
    }

    /// Names in call or construction position in the syntax of a macro that is
    /// not Rust. `unread` is what the walk could not read; there a name
    /// followed by `(` is taken as the call it looks like. A call cut in two
    /// (`work::<A, B>(x)`) shows in the whole only, which the walk knows
    /// better: possible at most, and no local.
    /// Operation: two passes over the tokens, own calls in closures.
    fn harvest_calls(&mut self, node: &syn::Macro, unread: &TokenStream) {
        if unread.is_empty() {
            return;
        }
        self.possible.in_test = self.names.in_test;
        for name in macro_tokens::idents_in_call_position(&node.tokens) {
            if self.named_bare(&name) != Named::Local {
                let names = self.here(name).all();
                names
                    .into_iter()
                    .for_each(|name| self.possible.record_head(name));
            }
        }
        let record = |name| self.record_spelled_call(name);
        macro_tokens::idents_in_call_position(unread).for_each(record);
        self.record_invocations(macro_tokens::invoked_names(unread).into_iter());
    }

    /// A component a macro's markup renders (`html! { <Comp /> }`): the proc
    /// macro behind it turned the function into a type, which is not expanded
    /// here, so possible at most. Only in `unread`, what no expression covers:
    /// Rust inside the markup (`{ (1 < limit).to_string() }`, a nested
    /// `stringify!`) is walked as what it is. Markup in `stringify!` renders
    /// nothing. A local hides no tag: a tag names a type, a local is a value.
    /// Operation: one pass over the tokens, own calls in the scan.
    fn record_tags(&mut self, unread: &TokenStream) {
        if self.surroundings != Surroundings::Spelled {
            self.record_possible_heads(macro_tokens::tag_names(unread));
        }
    }

    /// A component rendered in snake case (`rsx! { child_component { .. } }`),
    /// anywhere in what a macro is given: the walk may have read it as a
    /// struct literal, in a block or a `match` arm too. Possible at most, as
    /// another macro's syntax looks alike; nothing in `stringify!`.
    /// Operation: one pass over the tokens, own calls in the scan.
    fn record_snake_renders(&mut self, tokens: &TokenStream) {
        if self.surroundings != Surroundings::Spelled {
            self.record_possible_heads(snake_renders(tokens));
        }
    }

    /// Record `names` as possible heads, each read through the renames of
    /// the blocks around it.
    /// Operation: map, then inserts; own calls in closures.
    fn record_possible_heads(&mut self, names: impl IntoIterator<Item = String>) {
        self.possible.in_test = self.names.in_test;
        let names: Vec<String> = names
            .into_iter()
            .flat_map(|name| self.here(name).all())
            .collect();
        names
            .into_iter()
            .for_each(|name| self.possible.record_head(name));
    }

    /// A type named by a path: for a test, see `mention_type`; and a function
    /// component, which a proc macro turned into the type, is possibly used.
    /// Only a component's name: `Stat` after `use libc::stat as Stat`, or
    /// `Vec<u8>` beside a `fn Vec`, stands for no function. Nor does
    /// what `stringify!` spells.
    /// Operation: one possible record, own calls in the guard.
    pub(super) fn name_type(&mut self, path: &syn::Path) {
        self.mention_type(path, true);
        let last = path
            .segments
            .last()
            .map(|segment| segment.ident.to_string());
        let in_test = self.names.in_test;
        let named = last.filter(|name| self.components.may_name(name, in_test));
        let spelled = self.surroundings == Surroundings::Spelled;
        if let Some(name) = named.filter(|_| !spelled && !self.declared.leads_to_std(path)) {
            let names = self.here(name).all();
            self.possible.in_test = in_test;
            names
                .into_iter()
                .for_each(|name| self.possible.record_head(name));
        }
    }

    /// Record that one of the workspace's macros is invoked: what its body uses
    /// is used here. Only possibly so in generated code, or if the name has
    /// several definitions.
    /// Operation: filter + set choice, no own calls.
    fn record_invocations(&mut self, names: impl Iterator<Item = String>) {
        let in_test = self.names.in_test;
        let is_generated = self.surroundings.is_generated();
        self.possible.in_test = in_test;
        let macros = &self.own_macros;
        for name in names.filter(|name| macros.names.contains(name)) {
            let target = match is_generated || macros.ambiguous.contains(&name) {
                true => &mut self.possible,
                false => &mut self.names,
            };
            target.target().insert(invocation_of(name));
        }
    }

    /// Walk what a macro receives as the syntax it is, then look for calls in
    /// what could not be read.
    /// Operation: surroundings switch around the walk, own calls in the arms.
    pub(super) fn walk_macro_input(&mut self, node: &syn::Macro) {
        let outer = self.surroundings;
        let input = macro_input(node, &self.own_macros.names, self.names.in_test);
        self.surroundings = outer.inside(node, &input, &self.own_macros.names);
        let mut visit =
            |exprs: &[syn::Expr]| self.scoped(|v| exprs.iter().for_each(|expr| v.visit_expr(expr)));
        let mut unread = TokenStream::new();
        match input {
            MacroInput::Arguments(exprs) => visit(&exprs),
            MacroInput::Pieces(exprs, rest) => {
                visit(&exprs);
                self.record_tags(&rest);
                unread = rest;
            }
            MacroInput::Block(block) => self.visit_block(&block),
            MacroInput::Match(matched) => self.visit_expr_match(&matched),
        }
        self.record_snake_renders(&node.tokens);
        self.harvest_calls(node, &unread);
        self.surroundings = outer;
    }

    /// What the invocation of one of the workspace's macros runs: what stands
    /// at the positions it calls, what else it is given, and its body.
    /// `log::debug!` may be that of another crate, or the workspace's own in
    /// its library, so nothing about it is certain. `write!` calls a method of
    /// what it writes to, `write_fmt`.
    /// Operation: one exemption, then four records, own calls in the guards.
    pub(super) fn record_own_macro(&mut self, node: &syn::Macro) {
        let written = |name: &syn::PathSegment| name.ident == "write" || name.ident == "writeln";
        if node.path.segments.last().is_some_and(written) {
            self.possible.in_test = self.names.in_test;
            self.possible.record_head("write_fmt".to_string());
        }
        if self.declared.leads_to_std(&node.path) {
            return;
        }
        let outer = self.surroundings;
        let is_settled = outer.is_generated() || is_own(&node.path, &self.own_macros.names);
        if !is_settled {
            self.surroundings = Surroundings::Attribute;
        }
        let name = node.path.segments.last().map(|s| s.ident.to_string());
        self.record_invocations(name.into_iter());
        self.arguments_of_a_call_through(node);
        self.lead_to_arguments(node);
        self.reach_through_macro(node);
        self.surroundings = outer;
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
            .and_then(|s| self.own_macros.reach.get(&s.ident.to_string()))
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
    /// Operation: membership check, own call in the closure.
    fn arguments_of_a_call_through(&mut self, node: &syn::Macro) {
        let invoked = node.path.segments.last().map(|s| s.ident.to_string());
        let Some(positions) =
            invoked.and_then(|name| self.own_macros.call_through.get(&name).cloned())
        else {
            return;
        };
        let idents: Vec<String> = macro_params::called_arguments(&node.tokens, &positions)
            .iter()
            .flat_map(macro_tokens::all_idents)
            .collect();
        let record = |name| self.record_spelled_call(name);
        idents.into_iter().for_each(record);
    }
}
