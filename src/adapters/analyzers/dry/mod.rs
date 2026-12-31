mod alias_widening;
pub(crate) mod allow_scope;
pub(crate) mod attribute_refs;
pub(crate) mod body_uses;
pub mod boilerplate;
pub(crate) mod call_kinds;
pub(crate) mod call_rings;
mod call_targets;
pub(crate) mod comparisons;
mod components;
pub mod dead_code;
pub mod dead_types;
pub(crate) mod declared_fields;
pub(crate) mod declared_functions;
pub(crate) mod declared_types;
pub(crate) mod doc_scan;
pub(crate) mod expr_shape;
pub(crate) mod field_tokens;
pub(crate) mod field_uses;
pub mod fragment_context;
pub(crate) mod fragment_groups;
pub mod fragment_places;
pub mod fragments;
pub(crate) mod function_uses;
pub mod functions;
mod implicit_uses;
mod implied_readers;
pub(crate) mod inherited_allow;
pub(crate) mod liveness;
pub(crate) mod locals;
mod macro_calls;
pub(crate) mod macro_definitions;
pub(crate) mod macro_input;
pub(crate) mod macro_reach;
pub(crate) mod macro_syntax;
pub mod match_patterns;
pub(crate) mod near_duplicates;
mod own_macros;
mod path_uses;
pub(crate) mod resolved;
mod routes;
pub(crate) mod split_names;
pub mod token_threshold;
mod type_attributes;
pub(crate) mod type_references;
pub mod unread_fields;
pub(crate) mod unseen_code;
pub(crate) mod usage;
pub(crate) mod use_bindings;
pub mod wildcards;

use crate::adapters::shared::declared_function::DeclaredFunction;
use crate::adapters::shared::file_visitor::visit_all_files;
use crate::adapters::shared::normalize::NormalizedToken;

// ── Shared types ────────────────────────────────────────────────

/// A function with its normalized hash information, ready for duplicate detection.
pub struct FunctionHashEntry {
    pub name: String,
    pub qualified_name: String,
    pub file: String,
    pub line: usize,
    /// 0-based column of the name: with file and line its identity.
    pub column: usize,
    pub hash: u64,
    pub tokens: Vec<NormalizedToken>,
}

// ── Function hash collection ────────────────────────────────────

/// Collect function hashes from all parsed files.
/// Trivial: creates visitor and delegates to visit_all_files.
pub(crate) fn collect_function_hashes(
    parsed: &[(String, String, syn::File)],
    config: &crate::config::sections::DuplicatesConfig,
    test_code: &token_threshold::TestCode<'_>,
) -> Vec<FunctionHashEntry> {
    let mut collector = functions::FunctionCollector::new(config, test_code);
    visit_all_files(parsed, &mut collector);
    collector.entries
}

/// Collect declared function metadata from all parsed files.
/// Trivial: creates visitor and delegates to visit_all_files.
pub(crate) fn collect_declared_functions(
    parsed: &[(String, String, syn::File)],
) -> Vec<DeclaredFunction> {
    let mut collector =
        declared_functions::DeclaredFnCollector::new(inherited_allow::inherited_levels(parsed));
    visit_all_files(parsed, &mut collector);
    collector.functions
}

/// Collect declared type and constant metadata from all parsed files, and that
/// of the fields, marking those from test-only files as test code.
/// Operation: collection + flag pass, own calls hidden in the closures.
pub(crate) fn collect_declared_types(
    parsed: &[(String, String, syn::File)],
    cfg_test_files: &std::collections::HashSet<String>,
) -> (
    Vec<crate::adapters::shared::declared_type::DeclaredType>,
    declared_fields::DeclaredFields,
) {
    let mut collector =
        declared_types::DeclaredTypeCollector::new(inherited_allow::inherited_levels(parsed));
    visit_all_files(parsed, &mut collector);
    let (mut types, mut fields) = (collector.types, collector.fields);
    let is_test = |file: &String| cfg_test_files.contains(file);
    let of_tests = types.iter_mut().filter(|d| is_test(&d.file));
    of_tests.for_each(|d| d.is_test = true);
    let of_tests = fields.fields.iter_mut().filter(|d| is_test(&d.file));
    of_tests.for_each(|d| d.is_test = true);
    fields.excuse_units();
    (types, fields)
}

// ── Attribute helpers ───────────────────────────────────────────

// `has_cfg_test` and `has_test_attr` live in `adapters::shared::cfg_test`
// (multi-dimension utility). Re-exports keep existing call sites working.
pub(crate) use crate::adapters::shared::cfg_test::{has_cfg_test, has_test_attr, is_test_scope};

/// The `dead_code` lint level these attributes set, or `None` when they say
/// nothing about it and the surrounding scope decides.
///
/// Folded in **source order**, because that is how rustc resolves them: a later
/// attribute overrides an earlier one, so `#[deny(…)] #[allow(…)]` really is
/// allowed. The exception is `forbid`, which a later attribute may not relax.
/// `warn` and `deny` both land on "report it" — what matters is that they
/// revoke an inherited `allow`.
/// Integration: fold over the attributes, level lookup delegated.
pub(crate) fn dead_code_level(attrs: &[syn::Attribute]) -> Option<allow_scope::DeadCodeLevel> {
    attrs
        .iter()
        .filter_map(attribute_level)
        .fold(None, |current, next| match current {
            Some(allow_scope::DeadCodeLevel::Forbid) => current,
            _ => Some(next),
        })
}

/// The level one attribute sets for `dead_code`, or `None` when it is not a
/// lint attribute or names a different lint.
/// Operation: path lookup + lint-list check, own call in the guard.
fn attribute_level(attr: &syn::Attribute) -> Option<allow_scope::DeadCodeLevel> {
    let level = match () {
        _ if attr.path().is_ident("allow") || attr.path().is_ident("expect") => {
            allow_scope::DeadCodeLevel::Allow
        }
        _ if attr.path().is_ident("forbid") => allow_scope::DeadCodeLevel::Forbid,
        _ if attr.path().is_ident("warn") || attr.path().is_ident("deny") => {
            allow_scope::DeadCodeLevel::Report
        }
        _ => return None,
    };
    allow_contains_dead_code(attr).then_some(level)
}

/// True if this lint attribute names `dead_code`, or `unused`, the group it is
/// in. A `reason = "…"` may follow.
/// Operation: punctuated parse + any-match, no own calls.
fn allow_contains_dead_code(attr: &syn::Attribute) -> bool {
    attr.parse_args_with(syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated)
        .is_ok_and(|lints| {
            let mut lints = lints.iter().map(syn::Meta::path);
            lints.any(|p| p.is_ident("dead_code") || p.is_ident("unused"))
        })
}

/// Build qualified name from optional parent type and base name.
/// Operation: simple string formatting, no own calls.
fn qualify_name(parent: &Option<String>, name: &str) -> String {
    parent
        .as_ref()
        .map_or_else(|| name.to_string(), |p| [p.as_str(), "::", name].concat())
}

#[cfg(test)]
pub(crate) mod tests;
