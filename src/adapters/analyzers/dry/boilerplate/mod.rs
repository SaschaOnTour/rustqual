use crate::adapters::shared::text_names::placeholder_names;
use crate::config::sections::BoilerplateConfig;

// ── Result type ────────────────────────────────────────────────

/// A boilerplate pattern finding.
#[derive(Debug, Clone)]
pub struct BoilerplateFind {
    pub pattern_id: String,
    pub file: String,
    pub line: usize,
    /// For a find about one function, the 0-based column of its name, which
    /// then stands at `line`: which function it is.
    pub function_column: Option<usize>,
    pub struct_name: Option<String>,
    pub description: String,
    pub suggestion: String,
    pub suppressed: bool,
}

// ── Pattern enablement macro ───────────────────────────────────

/// Early-return if the given pattern ID is disabled in config.
macro_rules! pattern_guard {
    ($id:expr, $config:expr) => {
        if !$config.patterns.is_empty() && $config.patterns.iter().all(|p| p != $id) {
            return vec![];
        }
    };
}

/// Run a per-item finder over every item in every file, honouring the pattern
/// enable-list. Shared by the detectors that emit at most one find per item, so
/// each one is just its `*_find` predicate plus a one-line delegation here.
/// Operation: enable check + per-file item scan via closures.
pub(super) fn scan_items<F>(
    parsed: &[(String, String, syn::File)],
    config: &BoilerplateConfig,
    id: &str,
    find: F,
) -> Vec<BoilerplateFind>
where
    F: Fn(&syn::Item, &str) -> Option<BoilerplateFind>,
{
    if !config.patterns.is_empty() && config.patterns.iter().all(|p| p != id) {
        return vec![];
    }
    parsed
        .iter()
        .flat_map(|(file, _, syntax)| {
            syntax
                .items
                .iter()
                .filter_map(|item| find(item, file))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The `(signature, body)` of every function in an item: a free fn, or each
/// method of an impl block. Other items yield nothing. Shared by detectors that
/// inspect function bodies.
/// Operation: item match + impl-method filter in a closure.
pub(super) fn item_fns(item: &syn::Item) -> Vec<(&syn::Signature, &syn::Block)> {
    match item {
        syn::Item::Fn(f) => vec![(&f.sig, &f.block)],
        syn::Item::Impl(imp) => imp
            .items
            .iter()
            .filter_map(|sub| match sub {
                syn::ImplItem::Fn(m) => Some((&m.sig, &m.block)),
                _ => None,
            })
            .collect(),
        _ => vec![],
    }
}

// ── Helpers (called only from within closures for IOSP) ────────

pub(crate) fn trait_name_of(imp: &syn::ItemImpl) -> Option<String> {
    imp.trait_
        .as_ref()
        .and_then(|(_, path, _)| path.segments.last().map(|s| s.ident.to_string()))
}

pub(crate) fn self_type_of(imp: &syn::ItemImpl) -> Option<String> {
    if let syn::Type::Path(tp) = &*imp.self_ty {
        tp.path.segments.last().map(|s| s.ident.to_string())
    } else {
        None
    }
}

pub(crate) fn single_return_expr(block: &syn::Block) -> Option<&syn::Expr> {
    if block.stmts.len() == 1 {
        if let syn::Stmt::Expr(expr, None) = &block.stmts[0] {
            return Some(expr);
        }
    }
    None
}

pub(crate) fn is_self_field_access(expr: &syn::Expr) -> bool {
    if let syn::Expr::Field(f) = expr {
        if let syn::Expr::Path(p) = &*f.base {
            return p.path.segments.last().is_some_and(|s| s.ident == "self");
        }
    }
    false
}

pub(crate) fn is_default_value_expr(expr: &syn::Expr) -> bool {
    match expr {
        syn::Expr::Lit(lit) => match &lit.lit {
            syn::Lit::Int(i) => i.base10_parse::<i64>().ok() == Some(0),
            syn::Lit::Float(f) => f.base10_parse::<f64>().ok() == Some(0.0),
            syn::Lit::Bool(b) => !b.value,
            syn::Lit::Str(s) => s.value().is_empty(),
            _ => false,
        },
        syn::Expr::Path(p) => p.path.segments.last().is_some_and(|s| s.ident == "None"),
        syn::Expr::Call(call) => {
            if let syn::Expr::Path(p) = &*call.func {
                let segs: Vec<_> = p
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect();
                matches!(
                    segs.iter()
                        .map(|s| s.as_str())
                        .collect::<Vec<_>>()
                        .as_slice(),
                    ["Default", "default"]
                        | ["String", "new"]
                        | ["Vec", "new"]
                        | ["HashMap", "new"]
                        | ["HashSet", "new"]
                        | ["BTreeMap", "new"]
                        | ["BTreeSet", "new"]
                )
            } else {
                false
            }
        }
        syn::Expr::Macro(m) => {
            let name = m
                .mac
                .path
                .segments
                .last()
                .map(|s| s.ident.to_string())
                .unwrap_or_default();
            name == "vec" && m.mac.tokens.is_empty()
        }
        _ => false,
    }
}

/// Check if a match arm pattern is a simple enum variant pattern suitable for
/// repetitive enum mapping detection. Accepts unit variants (`Color::Red`) and
/// tuple-struct variants with only wildcard sub-patterns (`Action::Add(_)`).
/// Rejects or-patterns, top-level wildcards, tuple patterns, and variable bindings.
/// Operation: pattern matching, no own calls.
fn is_simple_enum_pattern(pat: &syn::Pat) -> bool {
    match pat {
        // Unit variant: `Color::Red`
        syn::Pat::Path(_) => true,
        // Tuple-struct variant: `Action::Add(_)` — only if all sub-patterns are wildcards
        syn::Pat::TupleStruct(ts) => ts.elems.iter().all(|p| matches!(p, syn::Pat::Wild(_))),
        // Struct variant: `Msg { .. }` — only if fields are empty (rest-only)
        syn::Pat::Struct(ps) => ps.fields.is_empty(),
        _ => false,
    }
}

/// Check if all match arms represent a repetitive enum-to-enum mapping.
/// Arms must have simple enum variant patterns (no or-patterns, wildcards, bindings)
/// and path or call bodies. No guards allowed.
/// Operation: iterates arms checking pattern + body constraints.
pub(crate) fn is_repetitive_enum_mapping(arms: &[syn::Arm]) -> bool {
    arms.iter().all(|arm| {
        // Guard expressions disqualify
        if arm.guard.is_some() {
            return false;
        }
        // Pattern must be a simple enum variant
        is_simple_enum_pattern(&arm.pat) && is_mapped_value(&arm.body)
    })
}

/// A value an arm maps its variant onto: a path (a variant, a constant), a
/// variant or tuple struct built from anything (`Shade::Red(x)`), what a type
/// makes of constants (`Box::new(Add)`, `u32::from(A)`, `Level::fast()`), or
/// what a function makes of constants alone (`make("a", -1)`). A call with
/// what the arm has (`print_json(report)`, `Self::print_json(report)`), or a
/// free function with nothing (`run_json()`), runs something: one per arm
/// dispatches, and maps nothing.
/// Operation: shape check.
fn is_mapped_value(body: &syn::Expr) -> bool {
    const PRIMITIVES: &[&str] = &[
        "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize",
        "f32", "f64", "bool", "char", "str",
    ];
    let is_type = |name: &str| name.starts_with(char::is_uppercase) || PRIMITIVES.contains(&name);
    // Whether a path's last name is a type's (a variant, a unit struct, a
    // constant), and whether a type stands in front of it. A lowercase name
    // behind a type (`Self::handle`) is a function handed on, no constant.
    let shape = |path: &syn::Path| {
        let mut names = path.segments.iter().rev().map(|s| s.ident.to_string());
        let last = names.next().is_some_and(|last| is_type(&last));
        (last, names.next().is_some_and(|q| is_type(&q)))
    };
    let constant = |arg: &syn::Expr| is_constant(arg, &|p| shape(p).0);
    match body {
        syn::Expr::Path(_) => true,
        syn::Expr::Call(call) => {
            let (builds, typed) = match &*call.func {
                syn::Expr::Path(p) => shape(&p.path),
                _ => (false, false),
            };
            let of_constants = call.args.iter().all(constant);
            builds || of_constants && (typed || !call.args.is_empty())
        }
        _ => false,
    }
}

/// Whether `arg` is a constant: a literal, a negated one, a path whose last
/// name is a type's (`type_named`), a variant or tuple struct built of
/// constants (`Some("a")`), or a macro whose input reads as constants alone
/// (`vec![1, 2]`, `include_bytes!("x")`); `vec![x]`, `Some(x)`,
/// `format!("{x}")` and a macro whose input reads as no expression may hold
/// what the arm has.
/// Operation: recursion over constructor arguments and macro inputs.
// qual:recursive
fn is_constant(arg: &syn::Expr, type_named: &dyn Fn(&syn::Path) -> bool) -> bool {
    match arg {
        syn::Expr::Lit(_) => true,
        // A macro is a constant if it reads as constants alone, none of them
        // a format string with a named placeholder (`format!("{report}")`).
        syn::Expr::Macro(m) => {
            let inner = crate::adapters::shared::macro_tokens::recover_exprs(&m.mac.tokens);
            let names = |e: &syn::Expr| match e {
                syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(text),
                    ..
                }) => !placeholder_names(&text.value()).is_empty(),
                _ => false,
            };
            !inner.is_empty()
                && !inner.iter().any(names)
                && inner.iter().all(|e| is_constant(e, type_named))
        }
        syn::Expr::Unary(u) => matches!(&*u.expr, syn::Expr::Lit(_)),
        syn::Expr::Path(p) => type_named(&p.path),
        syn::Expr::Call(call) => {
            let builds = matches!(&*call.func, syn::Expr::Path(p) if type_named(&p.path));
            builds && call.args.iter().all(|e| is_constant(e, type_named))
        }
        _ => false,
    }
}

pub(crate) fn count_field_clones(expr: &syn::Expr) -> usize {
    if let syn::Expr::Struct(s) = expr {
        s.fields
            .iter()
            .filter(|f| {
                matches!(&f.expr, syn::Expr::MethodCall(mc) if mc.method == "clone" && mc.args.is_empty())
            })
            .count()
    } else {
        0
    }
}

// ── Pattern modules ────────────────────────────────────────────

mod builder;
mod clone_conversion;
mod error_enum;
mod format_repetition;
mod getter_setter;
mod manual_default;
mod repetitive_match;
mod struct_update;
mod trivial_display;
mod trivial_from;

// ── Detection API ──────────────────────────────────────────────

/// Detect boilerplate patterns across parsed files.
/// Integration: orchestrates all 10 pattern checkers.
pub fn detect_boilerplate(
    parsed: &[(String, String, syn::File)],
    config: &BoilerplateConfig,
) -> Vec<BoilerplateFind> {
    let mut findings = trivial_from::check_trivial_from(parsed, config);
    findings.extend(trivial_display::check_trivial_display(parsed, config));
    findings.extend(getter_setter::check_manual_getter_setter(parsed, config));
    findings.extend(builder::check_builder_boilerplate(parsed, config));
    findings.extend(manual_default::check_manual_default(parsed, config));
    findings.extend(repetitive_match::check_repetitive_match(parsed, config));
    findings.extend(error_enum::check_error_enum_boilerplate(parsed, config));
    findings.extend(clone_conversion::check_clone_heavy_conversion(
        parsed, config,
    ));
    findings.extend(struct_update::check_repetitive_struct_update(
        parsed, config,
    ));
    findings.extend(format_repetition::check_format_repetition(parsed, config));
    findings
}

// ── Tests ──────────────────────────────────────────────────────

#[cfg(test)]
mod tests;
