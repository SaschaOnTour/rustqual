//! What the walk needs to know about the workspace's `macro_rules!` before it
//! starts.

use std::collections::{HashMap, HashSet};

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use syn::parse::Parser;

use super::macro_reach::{call_through_macros, macro_reach_of, MacroBodies, MacroReach};
use crate::adapters::shared::cfg_test::has_test_attr;
use crate::adapters::shared::macro_params::CalledPositions;

#[derive(Default)]
pub(super) struct OwnMacros {
    /// Every name an own macro goes by, a `use … as` alias included.
    pub(super) names: HashSet<String>,
    /// The aliases of each.
    pub(super) aliases: HashMap<String, Vec<String>>,
    /// The names more than one definition has. Which one an invocation runs is
    /// a matter of textual scope, which is not modelled.
    pub(super) ambiguous: HashSet<String>,
    /// Those that write a `#[test]`, themselves or through another one.
    pub(super) writing_tests: HashSet<String>,
    /// What each macro's definition names. A test that invokes it runs that,
    /// and the edge is invisible to a walker that does not expand macros.
    pub(super) reach: MacroReach,
    /// Macros that call through a metavariable, and which argument positions
    /// they apply — see `macro_reach::call_through_macros`. At an invocation of
    /// one of these, the argument at a called position is the function that
    /// really runs, and it arrives as a bare ident no token walk can recognise
    /// as a call.
    pub(super) call_through: CalledPositions,
}

impl OwnMacros {
    /// `renames` are the workspace's `use … as`, (alias, original).
    /// Operation: one map widened, then read, own calls in closures.
    pub(super) fn of(mut bodies: MacroBodies, renames: &[(String, String)]) -> Self {
        let mut aliases: HashMap<String, Vec<String>> = HashMap::new();
        for (alias, original) in renames.iter().filter(|(alias, name)| alias != name) {
            if let Some(definitions) = bodies.get(original).cloned() {
                bodies.entry(alias.clone()).or_default().extend(definitions);
                aliases
                    .entry(original.clone())
                    .or_default()
                    .push(alias.clone());
            }
        }
        let reach_of = || (macro_reach_of(&bodies), call_through_macros(&bodies));
        let (reach, call_through) = reach_of();
        let writes = |definitions: &Vec<TokenStream>| definitions.iter().any(writes_test);
        let writing = bodies.iter().filter(|(_, d)| writes(d));
        let writing: HashSet<&String> = writing.map(|(name, _)| name).collect();
        let leads_to_one = |names: &Vec<String>| names.iter().any(|name| writing.contains(name));
        let through = reach.iter().filter(|(_, names)| leads_to_one(names));
        let writing_tests = writing.iter().copied().chain(through.map(|(name, _)| name));
        let several = bodies
            .iter()
            .filter(|(_, definitions)| definitions.len() > 1);
        Self {
            writing_tests: writing_tests.cloned().collect(),
            ambiguous: several.map(|(name, _)| name.clone()).collect(),
            names: bodies.keys().cloned().collect(),
            aliases,
            reach,
            call_through,
        }
    }
}

/// Whether the tokens hold a test attribute, at whatever depth.
/// Operation: pairwise scan over the groups, own call in the closure.
fn writes_test(definition: &TokenStream) -> bool {
    let is_test = |inner: TokenStream| {
        let attribute = syn::Attribute::parse_outer.parse2(quote::quote! { #[#inner] });
        attribute.is_ok_and(|attribute| has_test_attr(&attribute))
    };
    let mut open = vec![definition.clone()];
    while let Some(stream) = open.pop() {
        let mut after_hash = false;
        for tree in stream {
            if let TokenTree::Group(group) = &tree {
                if after_hash && group.delimiter() == Delimiter::Bracket && is_test(group.stream())
                {
                    return true;
                }
                open.push(group.stream());
            }
            after_hash = matches!(&tree, TokenTree::Punct(mark) if mark.as_char() == '#');
        }
    }
    false
}
