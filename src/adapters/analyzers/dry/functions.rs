use std::collections::HashMap;

use syn::spanned::Spanned;
use syn::visit::Visit;

use super::near_duplicates::find_near_duplicates;
use super::token_threshold::{TestCode, TokenThreshold};
use super::{qualify_name, FunctionHashEntry};
use crate::adapters::shared::file_visitor::FileVisitor;
use crate::adapters::shared::item_shape::{impl_item_attrs, item_attrs, trait_item_attrs};
use crate::config::sections::DuplicatesConfig;

// ── FunctionCollector (for DRY hashing) ─────────────────────────

/// AST visitor that collects function bodies and computes their normalized hashes.
pub(crate) struct FunctionCollector<'a> {
    pub(crate) config: &'a DuplicatesConfig,
    threshold: TokenThreshold<'a>,
    pub(crate) file: String,
    pub(crate) entries: Vec<FunctionHashEntry>,
    parent_type: Option<String>,
    is_trait_impl: bool,
}

impl<'a> FunctionCollector<'a> {
    pub(crate) fn new(config: &'a DuplicatesConfig, test_code: &TestCode<'a>) -> Self {
        Self {
            config,
            threshold: TokenThreshold::new(config.min_tokens, test_code),
            file: String::new(),
            entries: Vec::new(),
            parent_type: None,
            is_trait_impl: false,
        }
    }
}

impl FileVisitor for FunctionCollector<'_> {
    fn reset_for_file(&mut self, file_path: &str) {
        self.file = file_path.to_string();
        self.threshold.enter_file(file_path);
        self.parent_type = None;
        self.is_trait_impl = false;
    }
}

impl FunctionCollector<'_> {
    /// Build a hash entry for a function body, applying config filters.
    /// Operation: config checks + normalize/hash calls in closure (lenient).
    fn build_hash_entry(
        &self,
        sig: &syn::Signature,
        body: &syn::Block,
        is_trait_impl: bool,
    ) -> Option<FunctionHashEntry> {
        let name = sig.ident.to_string();
        let start = sig.ident.span().start();
        if self.config.ignore_trait_impls && is_trait_impl {
            return None;
        }

        // Closure hides own calls to normalize_fn/structural_hash (lenient mode).
        let compute = |b: &syn::Block| {
            let tokens = crate::adapters::shared::normalize::normalize_fn(sig, b);
            let hash = crate::adapters::shared::normalize::structural_hash(&tokens);
            (tokens, hash)
        };
        let (tokens, hash) = compute(body);

        if tokens.is_empty() || tokens.len() < self.threshold.min_tokens() {
            return None;
        }

        let span = body.span();
        let line_count = span.end().line.saturating_sub(span.start().line) + 1;
        if line_count < self.config.min_lines {
            return None;
        }

        let qualify = |parent: &Option<String>, n: &str| qualify_name(parent, n);
        let qualified_name = qualify(&self.parent_type, &name);

        Some(FunctionHashEntry {
            name: name.to_string(),
            qualified_name,
            file: self.file.clone(),
            line: start.line,
            column: start.column,
            hash,
            tokens,
        })
    }
}

impl<'ast> Visit<'ast> for FunctionCollector<'_> {
    // `#[cfg(test)]` and the test attributes scope whatever they are on, and
    // these three dispatches see every item and associated item.
    fn visit_item(&mut self, node: &'ast syn::Item) {
        let outer = self.threshold.enter(item_attrs(node));
        syn::visit::visit_item(self, node);
        self.threshold.leave(outer);
    }

    fn visit_impl_item(&mut self, node: &'ast syn::ImplItem) {
        let outer = self.threshold.enter(impl_item_attrs(node));
        syn::visit::visit_impl_item(self, node);
        self.threshold.leave(outer);
    }

    fn visit_trait_item(&mut self, node: &'ast syn::TraitItem) {
        let outer = self.threshold.enter(trait_item_attrs(node));
        syn::visit::visit_trait_item(self, node);
        self.threshold.leave(outer);
    }

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        if let Some(entry) = self.build_hash_entry(&node.sig, &node.block, false) {
            self.entries.push(entry);
        }
        syn::visit::visit_item_fn(self, node);
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        let prev_parent = self.parent_type.take();
        let prev_is_trait = self.is_trait_impl;

        self.is_trait_impl = node.trait_.is_some();
        if let syn::Type::Path(tp) = &*node.self_ty {
            if let Some(seg) = tp.path.segments.last() {
                self.parent_type = Some(seg.ident.to_string());
            }
        }

        syn::visit::visit_item_impl(self, node);

        self.parent_type = prev_parent;
        self.is_trait_impl = prev_is_trait;
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        if let Some(entry) = self.build_hash_entry(&node.sig, &node.block, self.is_trait_impl) {
            self.entries.push(entry);
        }
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        if let Some(ref block) = node.default {
            if let Some(entry) = self.build_hash_entry(&node.sig, block, true) {
                self.entries.push(entry);
            }
        }
    }
}

// ── Result types ────────────────────────────────────────────────

/// A group of functions identified as duplicates.
#[derive(Debug, Clone)]
pub struct DuplicateGroup {
    pub entries: Vec<DuplicateEntry>,
    pub kind: DuplicateKind,
    pub suppressed: bool,
}

/// An individual function in a duplicate group.
#[derive(Debug, Clone)]
pub struct DuplicateEntry {
    pub name: String,
    pub qualified_name: String,
    pub file: String,
    pub line: usize,
    /// 0-based column of the name: with file and line its identity.
    pub column: usize,
}

/// The finding entries for the collected functions at `indices`.
/// Operation: entry construction, no own calls.
pub(crate) fn members<'a>(
    entries: &[FunctionHashEntry],
    indices: impl IntoIterator<Item = &'a usize>,
) -> Vec<DuplicateEntry> {
    indices
        .into_iter()
        .map(|&i| DuplicateEntry {
            name: entries[i].name.clone(),
            qualified_name: entries[i].qualified_name.clone(),
            file: entries[i].file.clone(),
            line: entries[i].line,
            column: entries[i].column,
        })
        .collect()
}

/// Classification of a duplicate group.
#[derive(Debug, Clone)]
pub enum DuplicateKind {
    /// Functions with identical normalized structure.
    Exact,
    /// Functions with high structural similarity. A finding has two sides,
    /// each a set of exact copies of one body; the first `first_side` entries
    /// are one side and the rest are the other.
    NearDuplicate { similarity: f64, first_side: usize },
}

// ── Detection API ───────────────────────────────────────────────

/// Detect duplicate functions across parsed files.
/// Integration: orchestrates hash collection, grouping, and near-duplicate search.
pub fn detect_duplicates(
    parsed: &[(String, String, syn::File)],
    config: &DuplicatesConfig,
    test_code: &TestCode<'_>,
) -> Vec<DuplicateGroup> {
    let entries = super::collect_function_hashes(parsed, config, test_code);
    let classes = hash_classes(&entries);
    let exact = group_exact_duplicates(&entries, &classes);
    let near = find_near_duplicates(&entries, &classes, config.similarity_threshold);
    merge_groups(exact, near)
}

/// Merge exact and near-duplicate groups into a single list.
/// Trivial: concatenation.
fn merge_groups(mut exact: Vec<DuplicateGroup>, near: Vec<DuplicateGroup>) -> Vec<DuplicateGroup> {
    exact.extend(near);
    exact
}

// ── Exact duplicate grouping ────────────────────────────────────

/// Partition entry indices by structural hash. Classes come in order of their
/// first member, so the output does not depend on hash-map iteration order.
/// Operation: hash-based grouping logic, no own calls.
pub(crate) fn hash_classes(entries: &[FunctionHashEntry]) -> Vec<Vec<usize>> {
    let mut class_of: HashMap<u64, usize> = HashMap::new();
    let mut classes: Vec<Vec<usize>> = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        let class = *class_of.entry(entry.hash).or_insert(classes.len());
        if class == classes.len() {
            classes.push(Vec::new());
        }
        classes[class].push(i);
    }
    classes
}

/// One exact-duplicate group per class with 2+ members.
/// Operation: filter + entry construction, no own calls.
pub(crate) fn group_exact_duplicates(
    entries: &[FunctionHashEntry],
    classes: &[Vec<usize>],
) -> Vec<DuplicateGroup> {
    classes
        .iter()
        .filter(|indices| indices.len() >= 2)
        .map(|indices| DuplicateGroup {
            entries: members(entries, indices),
            kind: DuplicateKind::Exact,
            suppressed: false,
        })
        .collect()
}
