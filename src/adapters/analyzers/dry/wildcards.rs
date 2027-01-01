use std::collections::HashSet;

use syn::visit::Visit;

use crate::adapters::shared::file_visitor::{visit_all_files, FileVisitor};

/// A wildcard import warning (e.g. `use crate::module::*`).
#[derive(Debug, Clone)]
pub struct WildcardImportWarning {
    /// File containing the wildcard import.
    pub file: String,
    /// Line number of the `use` statement.
    pub line: usize,
    /// 0-based column of its `use`: another item may stand on the line.
    pub column: usize,
    /// Full module path of the wildcard import (e.g. `crate::adapters::analyzers::iosp::*`).
    pub module_path: String,
    /// Line and column of the name of the function whose body holds the
    /// import; `None` at module level.
    pub function_at: Option<(usize, usize)>,
    /// Whether this warning is suppressed via `// qual:allow(dry)`.
    pub suppressed: bool,
}

/// Detect wildcard imports in parsed files.
/// Trivial: creates visitor and delegates to visit_all_files.
pub fn detect_wildcard_imports(
    parsed: &[(String, String, syn::File)],
    cfg_test_files: &std::collections::HashSet<String>,
) -> Vec<WildcardImportWarning> {
    let mut collector = WildcardCollector {
        cfg_test_files: cfg_test_files.clone(),
        file: String::new(),
        warnings: Vec::new(),
        in_test: false,
        file_is_test: false,
        current_fn: None,
    };
    visit_all_files(parsed, &mut collector);
    collector.warnings
}

struct WildcardCollector {
    cfg_test_files: HashSet<String>,
    file: String,
    warnings: Vec<WildcardImportWarning>,
    in_test: bool,
    file_is_test: bool,
    /// The function whose body the walk is in, by the place of its name.
    current_fn: Option<(usize, usize)>,
}

impl FileVisitor for WildcardCollector {
    fn reset_for_file(&mut self, file_path: &str) {
        // Whole-file test classification comes from the authoritative
        // cfg-test file set (checked against the raw path, matching the
        // set's keys). `self.file` is separately separator-normalised so
        // the emitted warning path is stable on Windows.
        self.file_is_test = self.cfg_test_files.contains(file_path);
        self.file = crate::adapters::source::filesystem::slashed_text(file_path);
        self.in_test = false;
        self.current_fn = None;
    }
}

impl WildcardCollector {
    /// Whether a glob import under `prefix` is exempt: bare `use super::*` in a
    /// test module, any import in a test file, or a `prelude` wildcard.
    /// Operation: boolean guard logic, no own calls.
    fn skip_glob(&self, prefix: &[String]) -> bool {
        (self.in_test && prefix == ["super"])
            || self.file_is_test
            || prefix.iter().any(|p| p == "prelude")
    }

    /// Record a wildcard-import warning for `prefix` at `(line, column)`.
    /// Operation: path formatting + push, no own calls.
    fn push_glob_warning(&mut self, prefix: &[String], (line, column): (usize, usize)) {
        let module_path = if prefix.is_empty() {
            "*".to_string()
        } else {
            format!("{}::*", prefix.join("::"))
        };
        self.warnings.push(WildcardImportWarning {
            file: self.file.clone(),
            line,
            column,
            module_path,
            function_at: self.current_fn,
            suppressed: false,
        });
    }

    /// Walk the body of the function named by `ident` as its own.
    /// Operation: scope bookkeeping around the walk.
    fn in_function(&mut self, ident: &syn::Ident, walk: impl FnOnce(&mut Self)) {
        let start = ident.span().start();
        let prev = self.current_fn.replace((start.line, start.column));
        walk(self);
        self.current_fn = prev;
    }
}

impl<'ast> Visit<'ast> for WildcardCollector {
    fn visit_item_use(&mut self, node: &'ast syn::ItemUse) {
        // Skip `pub use` / `pub(crate) use` re-exports — they are an API design pattern, not lazy imports.
        if !matches!(node.vis, syn::Visibility::Inherited) {
            return;
        }
        // Walk the use tree iteratively to find glob imports.
        let mut stack: Vec<(Vec<String>, &syn::UseTree)> = vec![(vec![], &node.tree)];
        while let Some((prefix, tree)) = stack.pop() {
            match tree {
                syn::UseTree::Path(p) => {
                    let mut new_prefix = prefix;
                    new_prefix.push(p.ident.to_string());
                    stack.push((new_prefix, &p.tree));
                }
                syn::UseTree::Glob(_) if !self.skip_glob(&prefix) => {
                    let at = node.use_token.span.start();
                    self.push_glob_warning(&prefix, (at.line, at.column));
                }
                syn::UseTree::Group(g) => {
                    for item in &g.items {
                        stack.push((prefix.clone(), item));
                    }
                }
                // Name and Rename are not globs, skip
                _ => {}
            }
        }
    }

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.in_function(&node.sig.ident, |c| syn::visit::visit_item_fn(c, node));
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        self.in_function(&node.sig.ident, |c| syn::visit::visit_impl_item_fn(c, node));
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        self.in_function(&node.sig.ident, |c| {
            syn::visit::visit_trait_item_fn(c, node)
        });
    }

    /// A module declared in a function's body owns its imports: no function
    /// does.
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        let prev = self.in_test;
        if super::has_cfg_test(&node.attrs) {
            self.in_test = true;
        }
        let outer_fn = self.current_fn.take();
        syn::visit::visit_item_mod(self, node);
        self.current_fn = outer_fn;
        self.in_test = prev;
    }
}
