//! What a macro invocation receives, as syntax that can be walked.
//!
//! `macro_tokens::recover_exprs` flattens a block to its expressions, which is
//! enough to find calls. Telling a local from a function needs the `let`s and
//! the patterns too, so here a block stays a block.
//!
//! What a macro does with a bare name depends on who wrote it. The workspace's
//! own `macro_rules!` can be read, and `name_of!(work)` may only spell `work`;
//! what a macro of another crate does cannot, so there the name is kept as a
//! possible use — `criterion_group!(benches, work)` runs it.

use std::collections::HashSet;

use proc_macro2::TokenStream;
use syn::parse::{ParseStream, Parser};
use syn::punctuated::Punctuated;
use syn::Token;

use super::expr_shape::bare_path;
use super::macro_syntax::readable_pieces;
use crate::adapters::shared::{macro_samples, macro_tokens};

/// The standard library's macros. They take plain Rust and bind no name.
pub(super) const STD_MACROS: [&str; 22] = [
    "assert",
    "assert_eq",
    "assert_ne",
    "cfg",
    "dbg",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "eprint",
    "eprintln",
    "format",
    "matches",
    "panic",
    "print",
    "println",
    "stringify",
    "todo",
    "unimplemented",
    "unreachable",
    "vec",
    "write",
    "writeln",
];

/// What surrounds the code being walked.
#[derive(Default, Clone, Copy, PartialEq)]
pub(super) enum Surroundings {
    #[default]
    Code,
    /// Expressions or statements a macro receives, other than one of the
    /// standard library. A call there is taken as one; what becomes of a mere
    /// name is the macro's business.
    Macro,
    /// Pieces of a macro's own syntax that happen to read as Rust.
    MacroSyntax,
    /// An attribute's arguments: whatever is named there, the macro reading it
    /// may use or not.
    Attribute,
    /// Turned into tokens (`quote!`): a name there is no use, a call, a tag or
    /// a type only a possible one — the generated code may run it.
    Quoted,
    /// Turned into text (`stringify!`): nothing runs, so a tag or a type there
    /// is none. A call still reads as a possible one.
    Spelled,
}

impl Surroundings {
    /// Whether even a call is only a possible one here.
    /// Trivial: variant check.
    pub(super) fn is_generated(self) -> bool {
        self.is_quotation() || self == Self::Attribute
    }

    /// Whether this is the input of `quote!` or `stringify!`.
    /// Trivial: variant check.
    pub(super) fn is_quotation(self) -> bool {
        matches!(self, Self::Quoted | Self::Spelled)
    }

    /// What surrounds the input of a macro invoked here. Quoting holds for
    /// everything inside; so does a macro's own syntax, whatever is in it.
    /// Operation: precedence dispatch, own call in the guard.
    pub(super) fn inside(
        self,
        node: &syn::Macro,
        input: &MacroInput,
        own_macros: &HashSet<String>,
    ) -> Self {
        let quotes = || macro_tokens::only_quotes(node);
        let spells = || macro_tokens::only_spells(node);
        let is_std = || is_std_macro(&node.path, own_macros);
        match (self, input) {
            (Self::Spelled, _) => Self::Spelled,
            _ if spells() => Self::Spelled,
            (Self::Quoted, _) => Self::Quoted,
            _ if quotes() => Self::Quoted,
            (Self::Attribute, _) => Self::Attribute,
            (Self::MacroSyntax, _) | (_, MacroInput::Pieces(..)) => Self::MacroSyntax,
            _ if is_std() => self,
            _ => Self::Macro,
        }
    }
}

pub(super) enum MacroInput {
    /// Comma-separated expressions. In production code and for the workspace's
    /// own macros, without those that are nothing but a name.
    Arguments(Vec<syn::Expr>),
    /// A body of statements: `run! { let x = 1; f(x) }`, `vec![x; 3]`.
    Block(syn::Block),
    /// `matches!(value, pattern if guard)`, as the `match` it expands to.
    Match(syn::ExprMatch),
    /// The expressions found in a foreign macro's own syntax
    /// (`phf_map! { "a" => work }`), and the tokens that are none.
    Pieces(Vec<syn::Expr>, TokenStream),
}

/// Read what `node` receives; `own_macros` are those the workspace defines. In
/// a test even what they are given as a bare name stays: `check!(parse, "1")`
/// runs it more often than not, and there a name too many only silences. So
/// does it for an own macro named like one of the standard library: which of
/// the two is in scope is not modelled.
/// Operation: parser dispatch in order, own calls in closures.
pub(super) fn macro_input(
    node: &syn::Macro,
    own_macros: &HashSet<String>,
    in_test: bool,
) -> MacroInput {
    let tokens = &node.tokens;
    let name = node.path.segments.last().map(|s| s.ident.to_string());
    let is_matches = matches!(name.as_deref(), Some("matches" | "assert_matches"));
    let matched = || matches_input.parse2(tokens.clone()).ok();
    let std_named = name
        .as_deref()
        .is_some_and(|name| STD_MACROS.contains(&name));
    let own = is_own(&node.path, own_macros) && !std_named;
    let keep = |expr: &syn::Expr| !own || in_test || bare_path(expr).is_none();
    let is_definition = name.as_deref() == Some("macro_rules");
    let pieces = || {
        let (exprs, unread) = match is_definition {
            true => definition_pieces(tokens),
            false => readable_pieces(tokens),
        };
        MacroInput::Pieces(exprs.into_iter().filter(keep).collect(), unread)
    };
    let list = Punctuated::<syn::Expr, Token![,]>::parse_terminated;
    if let Some(matched) = is_matches.then(matched).flatten() {
        MacroInput::Match(matched)
    } else if let Ok(exprs) = list.parse2(tokens.clone()) {
        MacroInput::Arguments(exprs.into_iter().filter(keep).collect())
    } else if let Ok(block) = syn::parse2(quote::quote! { { #tokens } }) {
        MacroInput::Block(block)
    } else {
        pieces()
    }
}

/// What an invocation puts in place, rule by rule: as a block where it reads as
/// Rust. Where it does not, its own locals cannot be told, so all that is left
/// is what looks like a call.
/// Operation: fold over the samples, no own calls.
pub(super) fn definition_pieces(definition: &TokenStream) -> (Vec<syn::Expr>, TokenStream) {
    let mut read = Vec::new();
    let mut unread = TokenStream::new();
    for body in macro_samples::sample_expansions(definition) {
        match syn::parse2::<syn::Expr>(quote::quote! { { #body } }) {
            Ok(block) => read.push(block),
            Err(_) => unread.extend(body),
        }
    }
    (read, unread)
}

/// Whether the workspace defines the macro at `path`. A path from another root
/// (`std::vec!`) names someone else's, whatever the workspace calls its own.
/// Operation: name lookup on the path's shape.
pub(super) fn is_own(path: &syn::Path, own_macros: &HashSet<String>) -> bool {
    let local_root = |ident: &syn::Ident| ident == "crate" || ident == "self" || ident == "super";
    let names: Vec<_> = path.segments.iter().map(|s| &s.ident).collect();
    match names.as_slice() {
        [name] => own_macros.contains(&name.to_string()),
        [root, .., name] => local_root(root) && own_macros.contains(&name.to_string()),
        [] => false,
    }
}

/// Whether the macro at `path` is one of the standard library, not one the
/// workspace or another crate (`ext::vec!`) calls the same.
/// Operation: name lookup on the path's shape, own call in the guard.
pub(super) fn is_std_macro(path: &syn::Path, own_macros: &HashSet<String>) -> bool {
    let std_root = |ident: &syn::Ident| ident == "std" || ident == "core" || ident == "alloc";
    let names: Vec<_> = path.segments.iter().map(|s| &s.ident).collect();
    let name = match names.as_slice() {
        [name] => Some(name),
        [root, .., name] if std_root(root) => Some(name),
        _ => None,
    };
    name.is_some_and(|name| STD_MACROS.iter().any(|known| *name == known))
        && !is_own(path, own_macros)
}

/// `value, pattern if guard` with an optional trailing comma.
/// Operation: sequential parse, no own calls.
fn matches_input(input: ParseStream<'_>) -> syn::Result<syn::ExprMatch> {
    let value: syn::Expr = input.parse()?;
    input.parse::<Token![,]>()?;
    let pattern = syn::Pat::parse_multi_with_leading_vert(input)?;
    let guard = input
        .peek(Token![if])
        .then(|| Ok::<_, syn::Error>((input.parse::<Token![if]>()?, input.parse::<syn::Expr>()?)))
        .transpose()?
        .map(|(_, condition)| quote::quote! { if #condition });
    input.parse::<Option<Token![,]>>()?;
    syn::parse2(quote::quote! { match (#value) { #pattern #guard => {} } })
}
