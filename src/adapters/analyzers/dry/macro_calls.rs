//! The calls a macro invocation makes: those in what it receives, and those its
//! definition adds.

use proc_macro2::TokenStream;
use syn::visit::Visit;

use super::call_targets::CallTargetCollector;
use super::locals::Named;
use super::macro_input::{macro_input, MacroInput};
use crate::adapters::shared::{macro_params, macro_tokens};

impl CallTargetCollector {
    /// Record a name the tokens show to be called. A local's name is no more
    /// than possible: `len(` may be `x.len(`.
    /// Operation: set choice, own call in the operand.
    pub(super) fn record_spelled_call(&mut self, name: String) {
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
                self.possible.record_head(name);
            }
        }
        let record = |name| self.record_spelled_call(name);
        macro_tokens::idents_in_call_position(unread).for_each(record);
    }

    /// Walk what a macro receives as the syntax it is, then look for calls in
    /// what could not be read.
    /// Operation: surroundings switch around the walk, own calls in the arms.
    pub(super) fn walk_macro_input(&mut self, node: &syn::Macro) {
        let outer = self.surroundings;
        let input = macro_input(node, &self.own_macros, self.names.in_test);
        self.surroundings = outer.inside(node, &input, &self.own_macros);
        let mut visit =
            |exprs: &[syn::Expr]| self.scoped(|v| exprs.iter().for_each(|expr| v.visit_expr(expr)));
        let mut unread = TokenStream::new();
        match input {
            MacroInput::Arguments(exprs) => visit(&exprs),
            MacroInput::Pieces(exprs, rest) => {
                visit(&exprs);
                unread = rest;
            }
            MacroInput::Block(block) => self.visit_block(&block),
            MacroInput::Match(matched) => self.visit_expr_match(&matched),
        }
        self.harvest_calls(node, &unread);
        self.surroundings = outer;
    }

    /// A macro invoked from a test runs what its definition names, so those
    /// names are test-reached. Only from test context: the same generosity on
    /// the production side would hide dead code, whereas here it can only
    /// suppress a finding.
    /// Operation: lookup + bulk insert, no own calls.
    pub(super) fn reach_through_macro(&mut self, node: &syn::Macro) {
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
    /// Operation: membership check, own call in the closure.
    pub(super) fn arguments_of_a_call_through(&mut self, node: &syn::Macro) {
        let invoked = node.path.segments.last().map(|s| s.ident.to_string());
        let Some(positions) = invoked.and_then(|name| self.call_through.get(&name).cloned()) else {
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
