//! Where fields are read, and where they are only filled.
//!
//! A struct literal and the left side of an assignment fill a field; any other
//! access and a pattern that binds it read it. `self.count += 1` counts as
//! filling: what it reads goes back into the field.

use std::collections::{HashMap, HashSet};

use proc_macro2::{Delimiter, Ident, TokenStream, TokenTree};
use syn::visit::{self, Visit};

use super::comparisons::{self, Operand};
use super::doc_scan::{DocLine, DocScanner};
use super::expr_shape::bare_path;
use super::field_tokens::{
    is_alone, is_label, is_member, is_shorthand, names_in, patterns_in, OwnUse, ValueMacros,
};
use super::macro_input::{macro_input, MacroInput};
use super::macro_reach::collect_macro_bodies;
use super::resolved::{place_of, Place};
use super::split_names::{
    collect_split, test_scoped_visits, ContextRefs, SplitCollector, SplitNames,
};
use crate::adapters::shared::macro_expansion::strategies;
use crate::adapters::shared::text_names::members_in;

/// What code does with a field it names, other than `.field`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldAt {
    /// It is given a value, and not read.
    Filled,
    /// A pattern takes its value out.
    Taken,
}

/// The places that name a field, by file.
pub(crate) type FieldPlaces = HashMap<String, HashMap<Place, FieldAt>>;

#[derive(Default)]
pub(crate) struct FieldUses {
    /// The names of the fields that are read.
    pub(crate) read: ContextRefs,
    pub(crate) places: FieldPlaces,
    /// The values that are compared as a whole, by file.
    pub(crate) compared: HashMap<String, Vec<Operand>>,
}

impl FieldUses {
    /// Integration: the workspace's macros, then one walk.
    pub(crate) fn of(
        parsed: &[(String, String, syn::File)],
        cfg_test_files: &HashSet<String>,
    ) -> Self {
        let mut collector = Collector {
            own_macros: ValueMacros::of(collect_macro_bodies(parsed)),
            ..Collector::default()
        };
        let names = collect_split(parsed, cfg_test_files, &mut collector);
        Self {
            read: names.refs,
            places: collector.places,
            compared: collector.compared,
        }
    }
}

#[derive(Default)]
struct Collector {
    names: SplitNames,
    own_macros: ValueMacros,
    file: String,
    places: FieldPlaces,
    compared: HashMap<String, Vec<Operand>>,
    docs: DocScanner,
    /// Whether the next macro stands where an item is declared. What it gets in
    /// `getters!(Shape { radius })` is no value then.
    declares: bool,
}

impl SplitCollector for Collector {
    fn names(&mut self) -> &mut SplitNames {
        &mut self.names
    }

    fn enter_file(&mut self, path: &str) {
        self.file = path.to_string();
    }
}

impl Collector {
    /// Operation: insert, no own calls.
    fn read(&mut self, name: &str) {
        let name = name.trim_start_matches("r#").to_string();
        self.names.target().insert(name);
    }

    /// Operation: insert, own call in the closure.
    fn note(&mut self, name: &Ident, what: FieldAt) {
        let place = || place_of(name);
        let places = self.places.entry(self.file.clone()).or_default();
        places.insert(place(), what);
    }

    /// Trivial: delegation.
    fn fill(&mut self, name: &Ident) {
        self.note(name, FieldAt::Filled);
    }

    /// Integration: the name and the place.
    fn take(&mut self, name: &Ident) {
        self.read(&name.to_string());
        self.note(name, FieldAt::Taken);
    }

    /// Operation: insert, no own calls.
    fn compare(&mut self, values: Vec<Operand>) {
        let compared = self.compared.entry(self.file.clone()).or_default();
        compared.extend(values);
    }

    /// The left side of an assignment. Only the last field of `a.b.c` is filled:
    /// `b` may be a reference, which the assignment goes through. `S { x: n } = s`
    /// takes `x` out, as a pattern does.
    /// Operation: one match, own calls in closures.
    fn assign(&mut self, target: &syn::Expr) {
        let mut walk = |target| self.visit_expr(target);
        match inside_parens(target) {
            syn::Expr::Struct(pattern) => {
                for field in &pattern.fields {
                    match (&field.member, &field.expr) {
                        (syn::Member::Named(name), syn::Expr::Infer(_)) => self.fill(name),
                        (syn::Member::Named(name), _) => self.take(name),
                        (syn::Member::Unnamed(_), _) => {}
                    }
                }
                let mut inner = |target| self.assign(target);
                pattern.fields.iter().for_each(|field| inner(&field.expr));
            }
            syn::Expr::Array(targets) => targets.elems.iter().for_each(|t| self.assign(t)),
            syn::Expr::Tuple(targets) => targets.elems.iter().for_each(|t| self.assign(t)),
            syn::Expr::Call(variant) => variant.args.iter().for_each(|t| self.assign(t)),
            syn::Expr::Field(field) => {
                walk(&field.base);
                if let syn::Member::Named(name) = &field.member {
                    self.fill(name);
                }
            }
            target => walk(target),
        }
    }

    /// Operation: filter + insert, own calls in closures.
    fn read_names(
        &mut self,
        tokens: &TokenStream,
        is_field: impl Fn(&[TokenTree], usize, Delimiter) -> bool,
    ) {
        let names = || names_in(tokens, is_field);
        let mut read = |name: Ident| self.read(&name.to_string());
        names().into_iter().for_each(&mut read);
    }

    /// A pattern in a macro's own syntax, which by itself looks like a struct
    /// literal: `S { x: n } => …`, `if let Some(S { x }) = …`.
    /// Operation: filter, own calls in closures.
    fn read_patterns(&mut self, tokens: &TokenStream) {
        let patterns = || patterns_in(tokens);
        let mut take = |patterns| {
            self.take_names(patterns, |tokens, at, around| {
                is_label(tokens, at) || is_shorthand(tokens, at, around)
            })
        };
        take(&patterns());
    }

    /// Operation: filter + insert, own calls in closures.
    fn take_names(
        &mut self,
        tokens: &TokenStream,
        is_field: impl Fn(&[TokenTree], usize, Delimiter) -> bool,
    ) {
        let names = || names_in(tokens, is_field);
        let mut take = |name: Ident| self.take(&name);
        names().into_iter().for_each(&mut take);
    }

    /// What a macro gets, where a lone name may be that of a field.
    /// Operation: two passes, own calls in closures.
    fn visit_arguments(&mut self, exprs: &[syn::Expr], names_fields: bool) {
        let path = |expr| bare_path(expr);
        let names = exprs.iter().filter_map(path).filter(|_| names_fields);
        let mut read = |name: &Ident| self.read(&name.to_string());
        names
            .filter_map(|path| path.get_ident())
            .for_each(&mut read);
        let mut visit = |expr| self.visit_expr(expr);
        exprs.iter().for_each(&mut visit);
    }

    /// `"{labels.heading}"`, as the macro of a user interface takes it.
    /// Operation: token walk, own calls in closures.
    fn read_texts(&mut self, tokens: &TokenStream) {
        let members = |text: String| members_in(&text).into_iter();
        let members = |text| members(text).filter(|(_, is_called)| !is_called);
        let mut open = vec![tokens.clone()];
        let mut found = Vec::new();
        while let Some(tokens) = open.pop() {
            for token in tokens {
                match token {
                    TokenTree::Literal(text) => found.extend(members(text.to_string())),
                    TokenTree::Group(group) => open.push(group.stream()),
                    _ => {}
                }
            }
        }
        let mut read = |(name, _): (String, bool)| self.read(&name);
        found.into_iter().for_each(&mut read);
    }

    /// An example in a doc comment, which is a test.
    /// Operation: one match, own calls in closures.
    fn read_doc(&mut self, line: &str) {
        let is_example = matches!(self.docs.line(line), DocLine::Example(_));
        let mut read = |tokens: &TokenStream| {
            let in_test = std::mem::replace(&mut self.names.in_test, true);
            self.read_names(tokens, |tokens, at, _| is_member(tokens, at));
            self.names.in_test = in_test;
        };
        let code = line.trim_start().trim_start_matches("# ");
        if let (true, Ok(tokens)) = (is_example, code.parse()) {
            read(&tokens);
        }
    }
}

/// Trivial: unwrap.
fn inside_parens(mut expr: &syn::Expr) -> &syn::Expr {
    while let syn::Expr::Paren(inner) = expr {
        expr = &inner.expr;
    }
    expr
}

/// Whether `op` puts its result into its left side.
/// Operation: variant check, no own calls.
fn is_compound(op: &syn::BinOp) -> bool {
    use syn::BinOp;
    matches!(
        op,
        BinOp::AddAssign(_)
            | BinOp::SubAssign(_)
            | BinOp::MulAssign(_)
            | BinOp::DivAssign(_)
            | BinOp::RemAssign(_)
            | BinOp::BitXorAssign(_)
            | BinOp::BitAndAssign(_)
            | BinOp::BitOrAssign(_)
            | BinOp::ShlAssign(_)
            | BinOp::ShrAssign(_)
    )
}

impl<'ast> Visit<'ast> for Collector {
    test_scoped_visits!();

    fn visit_expr_field(&mut self, node: &'ast syn::ExprField) {
        if let syn::Member::Named(name) = &node.member {
            self.read(&name.to_string());
        }
        visit::visit_expr_field(self, node);
    }

    fn visit_expr_assign(&mut self, node: &'ast syn::ExprAssign) {
        self.assign(&node.left);
        self.visit_expr(&node.right);
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        self.compare(comparisons::of_method_call(node));
        visit::visit_expr_method_call(self, node);
    }

    fn visit_expr_binary(&mut self, node: &'ast syn::ExprBinary) {
        self.compare(comparisons::of_binary(node));
        match is_compound(&node.op) {
            true => {
                self.assign(&node.left);
                self.visit_expr(&node.right);
            }
            false => visit::visit_expr_binary(self, node),
        }
    }

    fn visit_expr_struct(&mut self, node: &'ast syn::ExprStruct) {
        for field in &node.fields {
            if let syn::Member::Named(name) = &field.member {
                self.fill(name);
            }
        }
        visit::visit_expr_struct(self, node);
    }

    fn visit_pat_struct(&mut self, node: &'ast syn::PatStruct) {
        for field in &node.fields {
            match (&field.member, &*field.pat) {
                (syn::Member::Named(name), syn::Pat::Wild(_)) => self.fill(name),
                (syn::Member::Named(name), _) => self.take(name),
                (syn::Member::Unnamed(_), _) => {}
            }
        }
        visit::visit_pat_struct(self, node);
    }

    fn visit_item_macro(&mut self, node: &'ast syn::ItemMacro) {
        self.declares = !node.mac.path.is_ident("macro_rules");
        visit::visit_item_macro(self, node);
    }

    fn visit_impl_item_macro(&mut self, node: &'ast syn::ImplItemMacro) {
        self.declares = true;
        visit::visit_impl_item_macro(self, node);
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        let declares = std::mem::take(&mut self.declares);
        let OwnUse {
            is_own,
            names_fields,
            takes_pattern,
            compares,
        } = self.own_macros.use_of(&node.path);
        let names_fields = names_fields || declares;
        self.read_texts(&node.tokens);
        self.read_names(&node.tokens, |tokens, at, around| {
            is_own && is_alone(tokens, at, around)
        });
        // As in a test: keep what is only a name.
        match macro_input(node, &self.own_macros.names, true) {
            MacroInput::Arguments(exprs) => {
                self.compare(comparisons::of_macro(&node.path, compares, &exprs));
                self.visit_arguments(&exprs, names_fields);
            }
            MacroInput::Block(block) => return self.visit_block(&block),
            MacroInput::Match(matched) => self.visit_expr_match(&matched),
            MacroInput::Pieces(exprs, unread) => {
                self.visit_arguments(&exprs, names_fields);
                // The workspace's own macro may do anything with a name.
                self.read_names(&unread, |tokens, at, _| is_own || is_member(tokens, at));
                // `S { x, .. }` may be a pattern.
                self.read_names(&node.tokens, is_shorthand);
                self.read_patterns(&node.tokens);
            }
        }
        if takes_pattern || declares {
            self.take_names(&node.tokens, |tokens, at, around| {
                is_shorthand(tokens, at, around) || (is_own && is_label(tokens, at))
            });
        }
    }

    fn visit_attribute(&mut self, node: &'ast syn::Attribute) {
        // What a test macro draws from is plain Rust it runs.
        let drawn = strategies(&node.meta).unwrap_or_default();
        drawn.iter().for_each(|expr| self.visit_expr(expr));
        if let syn::Meta::NameValue(doc) = &node.meta {
            if let (true, syn::Expr::Lit(text)) = (doc.path.is_ident("doc"), &doc.value) {
                if let syn::Lit::Str(text) = &text.lit {
                    text.value().lines().for_each(|line| self.read_doc(line));
                }
            }
        }
    }
}
