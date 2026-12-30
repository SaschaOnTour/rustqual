mod calls;
mod counts;
mod delegation;
mod literals;
mod visit;

use delegation::{is_delegation_only_body, is_match_dispatch, is_trivial_match_arm};

use std::collections::HashMap;

use crate::adapters::shared::project_scope::ProjectScope;
use crate::config::Config;

use super::import_paths::{import_root, module_in_scope};
use super::local_items::LocalFn;
use super::local_targets::target_of;
use super::types::{CallOccurrence, ComplexityHotspot, LogicOccurrence, MagicNumberOccurrence};
use crate::domain::analysis_data::LocalCall;

/// Nesting depth at which a complexity hotspot is recorded.
pub(crate) const HOTSPOT_NESTING_DEPTH: usize = 3;

/// Visitor that collects all logic and call occurrences inside a function body.
pub(crate) struct BodyVisitor<'a> {
    pub config: &'a Config,
    pub scope: &'a ProjectScope,
    pub logic: Vec<LogicOccurrence>,
    pub own_calls: Vec<CallOccurrence>,
    /// For an own call its imports write otherwise, the call and that path.
    pub call_paths: Vec<(String, crate::adapters::analyzers::iosp::types::WrittenCall)>,
    /// Current nesting depth for closures (to optionally skip them)
    pub(super) closure_depth: usize,
    /// Whether we're inside a for-loop's iterator expression (skip logic there)
    pub(super) in_for_iter: bool,
    /// Current nesting depth for logic constructs (if/match/for/while/loop)
    pub(super) nesting_depth: usize,
    /// Maximum nesting depth observed
    pub max_nesting: usize,
    /// Current function name (for recursion detection)
    pub(super) current_fn_name: Option<String>,
    /// Whether we're inside an async block
    pub(super) async_block_depth: usize,
    /// Cognitive complexity score (SonarSource-style).
    pub cognitive_complexity: usize,
    /// Cyclomatic complexity score (starts at 1 for the base path).
    pub cyclomatic_complexity: usize,
    /// Locations with deep nesting contributing to complexity.
    pub complexity_hotspots: Vec<ComplexityHotspot>,
    /// Magic number literals found in non-const context.
    pub magic_numbers: Vec<MagicNumberOccurrence>,
    /// Last boolean operator seen (true=And, false=Or) for alternation tracking.
    pub(super) last_boolean_op: Option<bool>,
    /// Depth counter for const/static context (magic numbers are not flagged here).
    pub(super) in_const_context: usize,
    /// Depth counter for array index context (magic numbers are not flagged here).
    pub(super) in_index_context: usize,
    /// Number of unsafe blocks encountered.
    pub unsafe_block_count: usize,
    /// Number of `.unwrap()` calls encountered (all contexts including closures).
    pub unwrap_count: usize,
    /// Number of `.expect()` calls encountered (all contexts including closures).
    pub expect_count: usize,
    /// Number of `panic!` / `unreachable!` macro invocations (all contexts).
    pub panic_count: usize,
    /// Number of `todo!`/`unimplemented!` macro invocations (all contexts).
    pub todo_count: usize,
    /// Current impl type (for self.method() resolution).
    pub(super) parent_type: Option<String>,
    /// Parameter name → type name mapping (for receiver type resolution).
    pub(super) param_types: HashMap<String, String>,
    /// The functions the blocks around the walk declare, outermost first.
    pub(crate) visible: Vec<Vec<LocalFn>>,
}

impl<'a> BodyVisitor<'a> {
    pub fn new(
        config: &'a Config,
        scope: &'a ProjectScope,
        fn_name: Option<&str>,
        parent_type: Option<&str>,
        param_types: HashMap<String, String>,
    ) -> Self {
        Self {
            config,
            scope,
            logic: Vec::new(),
            own_calls: Vec::new(),
            call_paths: Vec::new(),
            closure_depth: 0,
            in_for_iter: false,
            nesting_depth: 0,
            max_nesting: 0,
            current_fn_name: fn_name.map(String::from),
            async_block_depth: 0,
            cognitive_complexity: 0,
            cyclomatic_complexity: 1, // base path
            complexity_hotspots: Vec::new(),
            magic_numbers: Vec::new(),
            last_boolean_op: None,
            in_const_context: 0,
            in_index_context: 0,
            unsafe_block_count: 0,
            unwrap_count: 0,
            expect_count: 0,
            panic_count: 0,
            todo_count: 0,
            parent_type: parent_type.map(String::from),
            param_types,
            visible: Vec::new(),
        }
    }

    /// Whether `call` (written with a leading `::` if `extern`) goes through
    /// a name from outside the workspace: one a `use` brings in from the
    /// standard library or a crate named with `::` (`io::Error::new` after
    /// `use std::io;`), or a first name that is no module where the call
    /// stands (`png::Encoder::new` in `codecs/png.rs`, `de::Error::custom`
    /// after `use serde::de;`). An item imported by a crate's name may be the
    /// workspace's (`use mytool::a;` in a binary of the package), which no
    /// `.rs` file says, so a lone or capitalised head is left to the scope.
    /// Operation: lookup + comparison.
    pub(super) fn imported_from_outside(&self, call: &str, extern_path: bool) -> bool {
        let root_of = |call: &str| import_root(&self.visible, call).unwrap_or_default();
        let in_scope = |head: &str| module_in_scope(&self.visible, &self.scope.modules, head);
        let standard = matches!(
            root_of(call).trim_start_matches("::"),
            "std" | "core" | "alloc"
        );
        let (head, through) = call.split_once("::").unwrap_or((call, ""));
        let own_type = |head: &str| {
            head.starts_with(char::is_uppercase)
                || self.scope.own_types.contains(head) && !self.scope.modules.contains(head)
        };
        let path_root = matches!(head, "crate" | "self" | "super") || own_type(head);
        let foreign_module = !through.is_empty() && !path_root && !in_scope(head);
        extern_path || standard || foreign_module
    }

    /// Whether `path`, a call as the `use`s in the outermost `within`
    /// scopes write it, is a function of the workspace: its head means what
    /// it means where the last of those `use`s stands (`png` after `use png
    /// as helpers;` is a crate there, whatever a body declares later).
    /// Operation: lookups.
    pub(super) fn own_through(&self, path: &str, within: usize) -> bool {
        let (head, rest) = path.split_once("::").unwrap_or((path, ""));
        let scopes = &self.visible[..within.min(self.visible.len())];
        let anchored = matches!(head, "crate" | "self" | "super");
        let typed = head.starts_with(char::is_uppercase);
        let reachable = anchored
            || rest.is_empty()
            || typed && !self.imported_from_outside(path, false)
            || module_in_scope(scopes, &self.scope.modules, head);
        let standard = matches!(head, "std" | "core" | "alloc");
        reachable && !standard && self.scope.is_own_function(path)
    }

    /// The functions declared in a body around it that `call` sees: looked
    /// up as `S::b` for `Self::b` in an `impl S`, and `self::b` as `b` among
    /// what the module around declares (the outermost scope: a module sees
    /// nothing of the blocks around it; outside a body it declares no local
    /// function).
    /// Operation: spelling + lookup.
    pub(super) fn local_target(&self, call: &str) -> Option<LocalCall> {
        let own = self.parent_type.as_deref();
        let own = own.map(|t| t.split('<').next().unwrap_or(t).trim());
        let in_module = call.strip_prefix("self::");
        let spelled = match (call.strip_prefix("Self::"), own, in_module) {
            (Some(rest), Some(own), _) => format!("{own}::{rest}"),
            (_, _, Some(rest)) => rest.to_string(),
            _ => call.to_string(),
        };
        let scopes = match in_module {
            Some(_) => &self.visible[..self.visible.len().min(1)],
            None => &self.visible[..],
        };
        let found = target_of(scopes, &spelled);
        found.map(|local| LocalCall {
            name: call.to_string(),
            ..local
        })
    }

    /// Resolve the type of a method call receiver expression.
    /// Returns Some(type_name) for `self` and simple parameter identifiers.
    /// Operation: pattern matching logic, no own calls.
    pub(super) fn resolve_receiver_type(&self, receiver: &syn::Expr) -> Option<&str> {
        match receiver {
            syn::Expr::Path(p) if p.path.is_ident("self") => self.parent_type.as_deref(),
            syn::Expr::Path(p) => {
                let ident = p.path.get_ident()?.to_string();
                self.param_types.get(&ident).map(|s| s.as_str())
            }
            _ => None,
        }
    }

    /// Check if a method call is an own call using type-aware resolution.
    /// Layer 1: receiver type known → check type's methods.
    /// Layer 2 fallback: receiver type unknown → check scope (conservative).
    /// Operation: conditional logic, no own calls.
    pub(super) fn is_type_resolved_own_method(&self, method: &str, receiver: &syn::Expr) -> bool {
        self.resolve_receiver_type(receiver)
            .map(|rt| self.scope.is_own_self_method(method, rt))
            .unwrap_or_else(|| self.scope.is_own_method(method))
    }

    /// Check if we're inside a closure or async block in lenient mode.
    /// Operation: boolean logic.
    pub(super) fn in_lenient_nested_context(&self) -> bool {
        !self.config.strict_closures && (self.closure_depth > 0 || self.async_block_depth > 0)
    }

    /// Record a logic occurrence, respecting closure depth in lenient mode.
    /// Operation: contains logic (if, &&) but no own calls.
    pub(super) fn record_logic(&mut self, kind: &str, span: proc_macro2::Span) {
        if !self.config.strict_closures && self.closure_depth > 0 {
            return;
        }
        if self.in_for_iter {
            return;
        }
        // Async blocks are treated like closures in lenient mode
        if self.async_block_depth > 0 && !self.config.strict_closures {
            return;
        }
        self.logic.push(LogicOccurrence {
            kind: kind.to_string(),
            line: span.start().line,
        });
    }

    /// The path a call's function expression names, as written: through
    /// parentheses and a reference (`(a)(x)`, `(&a)(x)`), with the type of a
    /// qualified path in front, its whole path (`m::S::a` for `<m::S>::a`,
    /// `S::a` for `<S as T>::a`), raw identifiers as their names (`a` for
    /// `r#a`).
    /// Operation: one join over the segments.
    pub(super) fn extract_call_name(expr: &syn::Expr) -> Option<String> {
        let segments = Self::call_segments(expr)?;
        let names: Vec<&str> = segments.iter().map(|(name, _)| name.as_str()).collect();
        Some(names.join("::"))
    }

    /// A call's function expression without the parentheses, groups and
    /// references around it (`(&a)` → `a`).
    /// Operation: loop over the wrappers.
    pub(super) fn peeled(expr: &syn::Expr) -> &syn::Expr {
        let mut expr = expr;
        loop {
            expr = match expr {
                syn::Expr::Paren(p) => &p.expr,
                syn::Expr::Group(g) => &g.expr,
                syn::Expr::Reference(r) => &r.expr,
                _ => return expr,
            };
        }
    }

    /// The segments of the path a call's function expression names, as
    /// `extract_call_name` reads them, each with the arguments it is written
    /// with, whitespace left out (`u16` of `G::<u16>`, of `<G<u16>>`).
    /// Operation: peel the wrappers, then splice the qualified type in.
    pub(super) fn call_segments(expr: &syn::Expr) -> Option<Vec<(String, Option<String>)>> {
        use quote::ToTokens;
        use syn::ext::IdentExt;
        let syn::Expr::Path(syn::ExprPath { qself, path, .. }) = Self::peeled(expr) else {
            return None;
        };
        let segment = |s: &syn::PathSegment| {
            let args = match &s.arguments {
                syn::PathArguments::AngleBracketed(args) => {
                    let args = args.args.to_token_stream().to_string();
                    Some(args.chars().filter(|c| !c.is_whitespace()).collect())
                }
                _ => None,
            };
            (s.ident.unraw().to_string(), args)
        };
        let mut segments: Vec<(String, Option<String>)> =
            path.segments.iter().map(segment).collect();
        if let Some(q) = qself {
            let syn::Type::Path(ty) = &*q.ty else {
                return None;
            };
            let leading = ty.path.leading_colon.map(|_| (String::new(), None));
            let named = ty.path.segments.iter().map(segment);
            let named: Vec<_> = leading.into_iter().chain(named).collect();
            segments.splice(..q.position.min(segments.len()), named);
        }
        Some(segments)
    }

    pub(super) fn is_iterator_method(method_name: &str) -> bool {
        matches!(
            method_name,
            "map"
                | "filter"
                | "filter_map"
                | "flat_map"
                | "for_each"
                | "fold"
                | "reduce"
                | "any"
                | "all"
                | "find"
                | "find_map"
                | "position"
                | "skip"
                | "take"
                | "skip_while"
                | "take_while"
                | "zip"
                | "enumerate"
                | "chain"
                | "inspect"
                | "partition"
                | "scan"
                | "peekable"
                | "sum"
                | "product"
                | "count"
                | "min"
                | "max"
                | "min_by"
                | "max_by"
                | "min_by_key"
                | "max_by_key"
                | "collect"
                | "iter"
                | "into_iter"
                | "iter_mut"
        )
    }

    /// Check if a call name is a recursive call to the current function.
    /// Operation: comparison logic.
    pub(super) fn is_recursive_call(&self, name: &str) -> bool {
        if let Some(ref fn_name) = self.current_fn_name {
            name == fn_name || name.ends_with(&format!("::{fn_name}"))
        } else {
            false
        }
    }

    /// Track nesting depth entry.
    pub(super) fn enter_nesting(&mut self) {
        self.nesting_depth += 1;
        if self.nesting_depth > self.max_nesting {
            self.max_nesting = self.nesting_depth;
        }
    }

    /// Track nesting depth exit.
    pub(super) fn exit_nesting(&mut self) {
        self.nesting_depth -= 1;
    }

    /// Record a magic number if detection is enabled and value is not in allowed list.
    /// Operation: string comparison logic, no own calls.
    pub(super) fn record_magic_number(&mut self, value: String, span: proc_macro2::Span) {
        if !self.config.complexity.detect_magic_numbers {
            return;
        }
        if self.in_const_context > 0 || self.in_index_context > 0 {
            return;
        }
        if self
            .config
            .complexity
            .allowed_magic_numbers
            .iter()
            .any(|a| a == &value)
        {
            return;
        }
        self.magic_numbers.push(MagicNumberOccurrence {
            line: span.start().line,
            value,
        });
    }

    /// Record a complexity hotspot if nesting is deep enough.
    /// Operation: comparison + push logic.
    pub(super) fn record_hotspot(&mut self, construct: &str, span: proc_macro2::Span) {
        if self.nesting_depth >= HOTSPOT_NESTING_DEPTH {
            self.complexity_hotspots.push(ComplexityHotspot {
                line: span.start().line,
                nesting_depth: self.nesting_depth,
                construct: construct.to_string(),
            });
        }
    }
}

#[cfg(test)]
mod tests;
