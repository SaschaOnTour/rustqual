use syn::spanned::Spanned;
use syn::visit::Visit;

use super::fragment_context::Region;
pub use super::fragment_context::{FragmentContext, Regions, StmtLines, StmtSpan, WindowIndex};
use super::fragment_groups::{
    index_windows, shared_fragments, stretches, SharedFragment, WindowEntry,
};
use super::token_threshold::{TestCode, TokenThreshold};
use crate::adapters::shared::file_visitor::{visit_all_files, FileVisitor};
use crate::adapters::shared::item_shape::{impl_item_attrs, item_attrs};
use crate::config::sections::DuplicatesConfig;

// ── Result types ────────────────────────────────────────────────

/// A group of matching code fragments across different functions.
#[derive(Debug, Clone)]
pub struct FragmentGroup {
    pub entries: Vec<FragmentEntry>,
    pub statement_count: usize,
    pub suppressed: bool,
    /// Set by detection; absent in a hand-built group, which then has only
    /// its own starts to go by.
    pub context: Option<std::sync::Arc<FragmentContext>>,
    /// The markers (`file`, line) that excused a pair of this group; set when
    /// suppressions are applied, so a marker that did is not called stale.
    pub used_markers: Vec<(String, usize)>,
}

/// An individual fragment location within a function.
#[derive(Debug, Clone)]
pub struct FragmentEntry {
    /// Which function this is, within one analysis run. Names do not tell:
    /// sibling modules may each have a `helper`.
    pub function: usize,
    pub qualified_name: String,
    pub file: String,
    /// Line and 0-based column of the function's name: which function it is
    /// for every reader after the analysis.
    pub function_at: (usize, usize),
    pub start_line: usize,
    /// 0-based column of its first statement: another item may stand on
    /// that line.
    pub start_column: usize,
    pub end_line: usize,
    /// Index of the statement the place begins at.
    pub first_stmt: usize,
    /// The last later start folded into this place because it overlaps it.
    /// Every start between, with the same run of windows, is one too.
    pub overlap_stmt: Option<usize>,
}

// ── Internal types ──────────────────────────────────────────────

/// Metadata for a function whose body was scanned for fragments.
pub(crate) struct FnInfo {
    qualified_name: String,
    file: String,
    /// Line and 0-based column of the function's name.
    name_at: (usize, usize),
    /// (start_line, end_line) for each top-level statement in the body.
    stmt_lines: Vec<StmtSpan>,
}

// ── Detection API ───────────────────────────────────────────────

/// Detect duplicate code fragments across parsed files.
/// Integration: orchestrates window collection, grouping, and entry building.
pub fn detect_fragments(
    parsed: &[(String, String, syn::File)],
    config: &DuplicatesConfig,
    test_code: &TestCode<'_>,
) -> Vec<FragmentGroup> {
    let (fn_infos, windows) = collect_all_windows(parsed, config, test_code);
    let shared = shared_fragments(&windows, config.min_statements);
    let context = std::sync::Arc::new(context_of(
        &windows,
        &fn_infos,
        &shared,
        config.min_statements,
    ));
    let mut groups = build_groups(shared, &fn_infos, &context);
    groups.retain(|g| !g.is_owned_by_longer_fragments());
    groups
}

// ── Window collection ───────────────────────────────────────────

/// Collect all statement windows from all functions in parsed files.
/// Trivial: creates visitor and delegates to visit_all_files.
fn collect_all_windows(
    parsed: &[(String, String, syn::File)],
    config: &DuplicatesConfig,
    test_code: &TestCode<'_>,
) -> (Vec<FnInfo>, Vec<WindowEntry>) {
    let mut collector = FragmentCollector {
        config,
        threshold: TokenThreshold::new(config.min_tokens, test_code),
        file: String::new(),
        fn_infos: Vec::new(),
        windows: Vec::new(),
        parent_type: None,
        is_trait_impl: false,
    };
    visit_all_files(parsed, &mut collector);
    (collector.fn_infos, collector.windows)
}

// ── Result building ─────────────────────────────────────────────

/// Resolve the locations of each shared fragment to names and source lines.
/// Operation: entry construction, line lookup hidden in a closure.
fn build_groups(
    shared: Vec<SharedFragment>,
    fn_infos: &[FnInfo],
    context: &std::sync::Arc<FragmentContext>,
) -> Vec<FragmentGroup> {
    let span = |info: &FnInfo, start: usize, end: usize| stmt_line_span(info, start, end);
    shared
        .into_iter()
        .map(|fragment| FragmentGroup {
            entries: fragment
                .locations
                .iter()
                .zip(&fragment.absorbed)
                .map(|(&(fn_idx, start), absorbed)| {
                    let info = &fn_infos[fn_idx];
                    let ((start_line, start_column), end_line) =
                        span(info, start, start + fragment.statement_count - 1);
                    FragmentEntry {
                        function: fn_idx,
                        qualified_name: info.qualified_name.clone(),
                        file: info.file.clone(),
                        function_at: info.name_at,
                        start_line,
                        start_column,
                        end_line,
                        first_stmt: start,
                        overlap_stmt: *absorbed,
                    }
                })
                .collect(),
            statement_count: fragment.statement_count,
            suppressed: false,
            context: Some(context.clone()),
            used_markers: Vec::new(),
        })
        .collect()
}

/// The windows and statement lines suppression looks things up in.
/// Operation: map construction.
fn context_of(
    windows: &[WindowEntry],
    fn_infos: &[FnInfo],
    shared: &[SharedFragment],
    window_size: usize,
) -> FragmentContext {
    let mut regions: std::collections::HashMap<usize, Vec<Region>> = Default::default();
    for (group, fragment) in shared.iter().enumerate() {
        for t in stretches(fragment) {
            regions.entry(t.function).or_default().push(Region {
                start: t.start,
                end: t.end,
                group,
                count: fragment.statement_count,
            });
        }
    }
    FragmentContext {
        windows: WindowIndex {
            hashes: index_windows(windows),
            window_size,
        },
        lines: StmtLines(fn_infos.iter().map(|i| i.stmt_lines.clone()).collect()),
        regions: Regions(regions),
    }
}

/// Source `(start_line, end_line)` for statements `start..=end` of `info`.
/// Operation: two indexed lookups, no own calls.
fn stmt_line_span(info: &FnInfo, start: usize, end: usize) -> ((usize, usize), usize) {
    let first = info.stmt_lines.get(start).map_or((0, 0), |s| s.start);
    let line_end = info.stmt_lines.get(end).map_or(first.0, |s| s.end_line);
    (first, line_end)
}

// ── FragmentCollector (AST visitor) ─────────────────────────────

/// AST visitor that collects statement windows from all function bodies.
struct FragmentCollector<'a> {
    config: &'a DuplicatesConfig,
    threshold: TokenThreshold<'a>,
    file: String,
    fn_infos: Vec<FnInfo>,
    windows: Vec<WindowEntry>,
    parent_type: Option<String>,
    is_trait_impl: bool,
}

impl FileVisitor for FragmentCollector<'_> {
    fn reset_for_file(&mut self, file_path: &str) {
        self.file = file_path.to_string();
        self.threshold.enter_file(file_path);
        self.parent_type = None;
        self.is_trait_impl = false;
    }
}

impl FragmentCollector<'_> {
    /// Process a function body: record fn_info and extract statement windows.
    /// Operation: window extraction logic; normalize/hash calls hidden in closure.
    fn process_body(&mut self, ident: &syn::Ident, body: &syn::Block) {
        if self.config.ignore_trait_impls && self.is_trait_impl {
            return;
        }

        let window_size = self.config.min_statements;
        if body.stmts.len() < window_size {
            return;
        }

        let stmt_lines: Vec<StmtSpan> = body
            .stmts
            .iter()
            .map(|s| {
                let (start, end) = (s.span().start(), s.span().end());
                StmtSpan {
                    start: (start.line, start.column),
                    end_line: end.line,
                }
            })
            .collect();

        let name = ident.to_string();
        let qualified_name = self
            .parent_type
            .as_ref()
            .map(|p| format!("{p}::{name}"))
            .unwrap_or(name);
        let start = ident.span().start();

        let fn_idx = self.fn_infos.len();
        self.fn_infos.push(FnInfo {
            qualified_name,
            file: self.file.clone(),
            name_at: (start.line, start.column),
            stmt_lines,
        });

        // Closure hides own calls to normalize_stmts/structural_hash (lenient mode)
        let compute_hash = |stmts: &[syn::Stmt]| {
            let tokens = crate::adapters::shared::normalize::normalize_stmts(stmts);
            let hash = crate::adapters::shared::normalize::structural_hash(&tokens);
            (tokens.len(), hash)
        };

        let min_tokens = self.threshold.min_tokens();
        for i in 0..=body.stmts.len() - window_size {
            let window_stmts = &body.stmts[i..i + window_size];
            let (token_count, hash) = compute_hash(window_stmts);
            // A window of nothing but items has no tokens: it is not alike, it is empty.
            if token_count > 0 && token_count >= min_tokens {
                self.windows.push(WindowEntry {
                    fn_idx,
                    stmt_start: i,
                    hash,
                });
            }
        }
    }
}

impl<'ast> Visit<'ast> for FragmentCollector<'_> {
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

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.process_body(&node.sig.ident, &node.block);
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
        self.process_body(&node.sig.ident, &node.block);
    }
}
