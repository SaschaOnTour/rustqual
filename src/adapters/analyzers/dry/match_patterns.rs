use std::collections::BTreeMap;

use syn::visit::Visit;

use crate::adapters::shared::file_visitor::{visit_all_files, FileVisitor};

/// Minimum number of match arms for a match to be considered.
const MIN_MATCH_ARMS: usize = 3;

/// Minimum number of instances of the same match pattern to flag as repeated.
const MIN_INSTANCES: usize = 3;

/// A group of repeated match patterns found across functions.
pub struct RepeatedMatchGroup {
    pub enum_name: String,
    pub entries: Vec<RepeatedMatchEntry>,
    pub suppressed: bool,
}

/// A single occurrence of a repeated match pattern.
pub struct RepeatedMatchEntry {
    pub file: String,
    pub line: usize,
    /// 0-based column of its `match`: another item may stand on the line.
    pub column: usize,
    pub function_name: String,
    /// Line and 0-based column of the function's name: which function the
    /// match stands in.
    pub function_at: (usize, usize),
    pub arm_count: usize,
}

/// Internal entry collected during AST walking.
pub(crate) struct CollectedMatch {
    pub(crate) file: String,
    pub(crate) line: usize,
    pub(crate) column: usize,
    pub(crate) function_name: String,
    pub(crate) function_at: (usize, usize),
    pub(crate) arm_count: usize,
    pub(crate) hash: u64,
    pub(crate) enum_name: String,
}

/// AST visitor that collects match expressions for repeated pattern detection.
struct MatchPatternCollector {
    file: String,
    collected: Vec<CollectedMatch>,
    /// Fully-qualified current-function name (e.g. `outer::Type::method`)
    /// so same-named items in different modules or impls aren't merged
    /// in grouping.
    current_fn: String,
    /// Line and column of the current function's name.
    current_fn_at: (usize, usize),
    /// Enclosing `impl Type` type name while visiting its methods; empty
    /// for free functions.
    current_impl_type: String,
    /// Module-path stack (innermost last) from any enclosing inline
    /// `mod` declarations. Used to qualify free functions and impl
    /// types with their module prefix.
    module_stack: Vec<String>,
}

impl FileVisitor for MatchPatternCollector {
    fn reset_for_file(&mut self, file_path: &str) {
        // Normalise separators for deterministic findings across OSes,
        // matching the other DRY collectors (e.g. wildcards.rs).
        self.file = crate::adapters::source::filesystem::slashed_text(file_path);
        self.current_fn = String::new();
        self.current_fn_at = (0, 0);
        self.current_impl_type = String::new();
        self.module_stack.clear();
    }
}

/// Join `stack` with `::` and append `tail`. Empty stack → `tail` as-is.
/// Operation: string-joining logic, no own calls.
fn qualify_with_modules(stack: &[String], tail: &str) -> String {
    if stack.is_empty() {
        tail.to_string()
    } else {
        format!("{}::{}", stack.join("::"), tail)
    }
}

impl MatchPatternCollector {
    /// Walk a method named by `ident` with it as the current function:
    /// `mod1::mod2::Type::method` (or shorter if the impl / module stack is
    /// empty).
    /// Operation: scope bookkeeping around the walk.
    fn method_scope(&mut self, ident: &syn::Ident, walk: impl FnOnce(&mut Self)) {
        let method = ident.to_string();
        let type_qualified = if self.current_impl_type.is_empty() {
            method
        } else {
            format!("{}::{}", self.current_impl_type, method)
        };
        let qualified = qualify_with_modules(&self.module_stack, &type_qualified);
        let start = ident.span().start();
        let prev = std::mem::replace(&mut self.current_fn, qualified);
        let prev_at = std::mem::replace(&mut self.current_fn_at, (start.line, start.column));
        walk(self);
        self.current_fn = prev;
        self.current_fn_at = prev_at;
    }
}

impl<'ast> Visit<'ast> for MatchPatternCollector {
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        let qualified = qualify_with_modules(&self.module_stack, &node.sig.ident.to_string());
        let start = node.sig.ident.span().start();
        let prev = std::mem::replace(&mut self.current_fn, qualified);
        let prev_at = std::mem::replace(&mut self.current_fn_at, (start.line, start.column));
        syn::visit::visit_item_fn(self, node);
        self.current_fn = prev;
        self.current_fn_at = prev_at;
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        self.method_scope(&node.sig.ident, |c| syn::visit::visit_impl_item_fn(c, node));
    }

    /// A default method of a trait is a function of its own, named
    /// `Trait::method`; a signature without a body holds no match.
    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        if node.default.is_some() {
            self.method_scope(&node.sig.ident, |c| {
                syn::visit::visit_trait_item_fn(c, node)
            });
        }
    }

    fn visit_item_trait(&mut self, node: &'ast syn::ItemTrait) {
        let prev = std::mem::replace(&mut self.current_impl_type, node.ident.to_string());
        syn::visit::visit_item_trait(self, node);
        self.current_impl_type = prev;
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        // Track the Self-type so nested methods render as `Type::method`.
        let type_name = match &*node.self_ty {
            syn::Type::Path(tp) => tp
                .path
                .segments
                .last()
                .map(|s| s.ident.to_string())
                .unwrap_or_default(),
            _ => String::new(),
        };
        let prev = std::mem::replace(&mut self.current_impl_type, type_name);
        syn::visit::visit_item_impl(self, node);
        self.current_impl_type = prev;
    }

    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        // Push the module name only for inline modules — a bare
        // `mod name;` declaration has `content == None` and its body
        // lives in a separate file the outer walk visits separately.
        let pushed = if node.content.is_some() {
            self.module_stack.push(node.ident.to_string());
            true
        } else {
            false
        };
        syn::visit::visit_item_mod(self, node);
        if pushed {
            self.module_stack.pop();
        }
    }

    fn visit_expr_match(&mut self, node: &'ast syn::ExprMatch) {
        if node.arms.len() >= MIN_MATCH_ARMS && !self.current_fn.is_empty() {
            let normalize = |match_expr: &syn::ExprMatch| {
                let stmt = syn::Stmt::Expr(syn::Expr::Match(match_expr.clone()), None);
                let tokens = crate::adapters::shared::normalize::normalize_stmts(&[stmt]);
                crate::adapters::shared::normalize::structural_hash(&tokens)
            };
            let hash = normalize(node);
            let enum_name = extract_enum_name(node);
            let at = node.match_token.span.start();

            self.collected.push(CollectedMatch {
                file: self.file.clone(),
                line: at.line,
                column: at.column,
                function_name: self.current_fn.clone(),
                function_at: self.current_fn_at,
                arm_count: node.arms.len(),
                hash,
                enum_name,
            });
        }
        syn::visit::visit_expr_match(self, node);
    }
}

/// Detect repeated match patterns across parsed files.
/// Integration: creates collector, calls visit_all_files, calls group function.
pub fn detect_repeated_matches(parsed: &[(String, String, syn::File)]) -> Vec<RepeatedMatchGroup> {
    let mut collector = MatchPatternCollector {
        file: String::new(),
        collected: Vec::new(),
        current_fn: String::new(),
        current_fn_at: (0, 0),
        current_impl_type: String::new(),
        module_stack: Vec::new(),
    };
    visit_all_files(parsed, &mut collector);
    group_repeated_patterns(collector.collected)
}

/// Group collected match entries by hash and filter to repeated patterns.
/// Operation: hash grouping + filtering logic, no own calls.
/// Project one hash bucket into a reported group, ordering its entries by
/// (file, line, function) so the output is stable regardless of visit order.
/// Operation: projection + sort, no own calls.
fn project_group(entries: Vec<CollectedMatch>) -> RepeatedMatchGroup {
    let enum_name = entries
        .first()
        .map(|e| e.enum_name.clone())
        .unwrap_or_default();
    let mut projected: Vec<RepeatedMatchEntry> = entries
        .into_iter()
        .map(|e| RepeatedMatchEntry {
            file: e.file,
            line: e.line,
            column: e.column,
            function_name: e.function_name,
            function_at: e.function_at,
            arm_count: e.arm_count,
        })
        .collect();
    projected.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then(a.line.cmp(&b.line))
            .then(a.function_name.cmp(&b.function_name))
    });
    RepeatedMatchGroup {
        enum_name,
        entries: projected,
        suppressed: false,
    }
}

pub(crate) fn group_repeated_patterns(collected: Vec<CollectedMatch>) -> Vec<RepeatedMatchGroup> {
    let mut groups: BTreeMap<u64, Vec<CollectedMatch>> = BTreeMap::new();
    for entry in collected {
        groups.entry(entry.hash).or_default().push(entry);
    }

    let mut result: Vec<RepeatedMatchGroup> = groups
        .into_iter()
        .filter(|(_hash, entries)| {
            if entries.len() < MIN_INSTANCES {
                return false;
            }
            let mut seen = std::collections::HashSet::new();
            entries.iter().any(|e| !seen.insert(&e.function_name)) || seen.len() >= 2
        })
        .map(|(_hash, entries)| project_group(entries))
        .collect();

    // Group ordering: most-repeated first, ties broken by enum_name and then
    // by the first entry's location. Several on one line keep the order of
    // their hashes.
    result.sort_by(|a, b| {
        b.entries
            .len()
            .cmp(&a.entries.len())
            .then(a.enum_name.cmp(&b.enum_name))
            .then_with(|| match (a.entries.first(), b.entries.first()) {
                (Some(a0), Some(b0)) => a0.file.cmp(&b0.file).then(a0.line.cmp(&b0.line)),
                (Some(_), None) => std::cmp::Ordering::Greater,
                (None, Some(_)) => std::cmp::Ordering::Less,
                (None, None) => std::cmp::Ordering::Equal,
            })
    });
    result
}

/// Extract the enum name from a match expression's arm patterns (best effort).
/// Operation: pattern matching on arm patterns, no own calls.
pub(crate) fn extract_enum_name(match_expr: &syn::ExprMatch) -> String {
    let from_path = |path: &syn::Path| -> Option<String> {
        if path.segments.len() >= 2 {
            Some(path.segments[path.segments.len() - 2].ident.to_string())
        } else {
            None
        }
    };
    for arm in &match_expr.arms {
        let name = match &arm.pat {
            syn::Pat::Path(p) => from_path(&p.path),
            syn::Pat::TupleStruct(ts) => from_path(&ts.path),
            syn::Pat::Struct(ps) => from_path(&ps.path),
            _ => None,
        };
        if let Some(n) = name {
            return n;
        }
    }
    "(unknown)".to_string()
}
