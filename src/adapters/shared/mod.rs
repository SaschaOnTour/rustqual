//! Cross-analyzer utilities.
//!
//! Things that multiple analyzer adapters need (AST normalization for
//! DRY and duplicate detection, common visitor helpers, shared types
//! outside the Domain) live here. Nothing in this module is allowed to
//! depend on a specific analyzer.
pub(crate) mod cfg_formula;
pub(crate) mod cfg_prune;
pub mod cfg_test;
pub mod cfg_test_files;
pub(crate) mod child_paths;
pub(crate) mod crate_roots;
pub mod declared_field;
pub mod declared_function;
pub mod declared_type;
pub mod file_to_module;
pub mod file_visitor;
pub mod fragment_match;
pub(crate) mod item_shape;
pub(crate) mod lint_levels;
pub(crate) mod macro_declarations;
pub mod macro_expansion;
pub mod macro_params;
pub(crate) mod macro_samples;
pub mod macro_tokens;
pub(crate) mod marked_declaration;
pub(crate) mod mount_conditions;
pub mod normalize;
pub(crate) mod path_attributes;
pub(crate) mod path_segments;
pub mod project_scope;
pub(crate) mod reachability;
pub(crate) mod snake_renders;
pub(crate) mod text_names;
mod trivial_accessors;
pub mod use_tree;
pub(crate) mod workspace;

#[cfg(test)]
mod tests;
