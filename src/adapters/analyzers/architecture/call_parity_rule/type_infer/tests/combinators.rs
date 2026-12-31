//! Tests for the stdlib-combinator return-type table.
//!
//! Each stdlib wrapper gets positive tests (method resolves to expected
//! return type) and negative tests (closure-dependent methods stay
//! unresolved).

use crate::adapters::analyzers::architecture::call_parity_rule::type_infer::{
    combinator_return, CanonicalType,
};

fn t() -> CanonicalType {
    CanonicalType::path(["crate", "app", "T"])
}

// ── Result<T, E> ─────────────────────────────────────────────────

#[test]
fn test_result_unwrap_yields_t() {
    let res = CanonicalType::Result(Box::new(t()));
    assert_eq!(combinator_return(&res, "unwrap"), Some(t()));
}

#[test]
fn test_result_expect_yields_t() {
    let res = CanonicalType::Result(Box::new(t()));
    assert_eq!(combinator_return(&res, "expect"), Some(t()));
}

#[test]
fn test_result_unwrap_or_yields_t() {
    let res = CanonicalType::Result(Box::new(t()));
    assert_eq!(combinator_return(&res, "unwrap_or"), Some(t()));
    assert_eq!(combinator_return(&res, "unwrap_or_else"), Some(t()));
    assert_eq!(combinator_return(&res, "unwrap_or_default"), Some(t()));
}

#[test]
fn test_result_ok_yields_option_t() {
    let res = CanonicalType::Result(Box::new(t()));
    assert_eq!(
        combinator_return(&res, "ok"),
        Some(CanonicalType::Option(Box::new(t())))
    );
}

#[test]
fn test_result_err_yields_option_opaque() {
    let res = CanonicalType::Result(Box::new(t()));
    assert_eq!(
        combinator_return(&res, "err"),
        Some(CanonicalType::Option(Box::new(CanonicalType::Opaque)))
    );
}

#[test]
fn test_result_map_err_preserves_ok_type() {
    let res = CanonicalType::Result(Box::new(t()));
    assert_eq!(
        combinator_return(&res, "map_err"),
        Some(CanonicalType::Result(Box::new(t())))
    );
}

#[test]
fn test_result_or_else_preserves_ok_type() {
    let res = CanonicalType::Result(Box::new(t()));
    assert_eq!(
        combinator_return(&res, "or_else"),
        Some(CanonicalType::Result(Box::new(t())))
    );
}

#[test]
fn test_result_inspect_variants_preserve_wrapper() {
    // `.inspect(|t| …)` and `.inspect_err(|e| …)` are observers — they
    // hand the closure a borrow and return the *same* `Result<T, E>`,
    // independent of the closure's return type. Stays resolved.
    let res = CanonicalType::Result(Box::new(t()));
    let expected = Some(CanonicalType::Result(Box::new(t())));
    assert_eq!(combinator_return(&res, "inspect"), expected);
    assert_eq!(combinator_return(&res, "inspect_err"), expected);
}

#[test]
fn test_result_as_ref_as_mut_preserve_wrapper() {
    // `Result::as_ref()` returns `Result<&T, &E>` and `Result::as_mut`
    // returns `Result<&mut T, &mut E>`. The resolver strips references,
    // so for inference purposes both keep the receiver's `Result<T>`
    // shape — `open().as_ref().unwrap().diff()` must stay resolvable.
    let res = CanonicalType::Result(Box::new(t()));
    let expected = Some(CanonicalType::Result(Box::new(t())));
    assert_eq!(combinator_return(&res, "as_ref"), expected);
    assert_eq!(combinator_return(&res, "as_mut"), expected);
}

#[test]
fn test_result_map_is_unresolved() {
    // `.map(|x| ...)` depends on the closure — unresolved by design.
    let res = CanonicalType::Result(Box::new(t()));
    assert_eq!(combinator_return(&res, "map"), None);
}

#[test]
fn test_result_and_then_is_unresolved() {
    let res = CanonicalType::Result(Box::new(t()));
    assert_eq!(combinator_return(&res, "and_then"), None);
}

#[test]
fn test_result_unknown_method_is_none() {
    let res = CanonicalType::Result(Box::new(t()));
    assert_eq!(combinator_return(&res, "totally_made_up"), None);
}

// ── Option<T> ────────────────────────────────────────────────────

#[test]
fn test_option_unwrap_yields_t() {
    let opt = CanonicalType::Option(Box::new(t()));
    assert_eq!(combinator_return(&opt, "unwrap"), Some(t()));
}

#[test]
fn test_option_unwrap_or_yields_t() {
    let opt = CanonicalType::Option(Box::new(t()));
    assert_eq!(combinator_return(&opt, "unwrap_or"), Some(t()));
    assert_eq!(combinator_return(&opt, "unwrap_or_else"), Some(t()));
    assert_eq!(combinator_return(&opt, "unwrap_or_default"), Some(t()));
}

#[test]
fn test_option_ok_or_yields_result_t() {
    let opt = CanonicalType::Option(Box::new(t()));
    assert_eq!(
        combinator_return(&opt, "ok_or"),
        Some(CanonicalType::Result(Box::new(t())))
    );
    assert_eq!(
        combinator_return(&opt, "ok_or_else"),
        Some(CanonicalType::Result(Box::new(t())))
    );
}

#[test]
fn test_option_preserve_wrapper_methods() {
    let opt = CanonicalType::Option(Box::new(t()));
    for method in [
        "or", "or_else", "filter", "take", "replace", "as_ref", "as_mut", "cloned", "copied",
        "inspect",
    ] {
        assert_eq!(
            combinator_return(&opt, method),
            Some(CanonicalType::Option(Box::new(t()))),
            "method: {}",
            method
        );
    }
}

#[test]
fn test_option_map_is_unresolved() {
    let opt = CanonicalType::Option(Box::new(t()));
    assert_eq!(combinator_return(&opt, "map"), None);
}

#[test]
fn test_option_and_then_is_unresolved() {
    let opt = CanonicalType::Option(Box::new(t()));
    assert_eq!(combinator_return(&opt, "and_then"), None);
}

// ── Non-wrapper receivers ────────────────────────────────────────

#[test]
fn test_path_receiver_is_none() {
    // Non-wrapper type — combinator table doesn't apply.
    assert_eq!(combinator_return(&t(), "unwrap"), None);
}

#[test]
fn test_opaque_receiver_is_none() {
    assert_eq!(combinator_return(&CanonicalType::Opaque, "unwrap"), None);
}

#[test]
fn test_slice_receiver_is_none() {
    let slice = CanonicalType::Slice(Box::new(t()));
    assert_eq!(combinator_return(&slice, "iter"), None);
}

// ── End-to-end: chain via Result combinator ──────────────────────

#[test]
fn test_result_chain_unwrap_then_field() {
    // Verifies that combinator lookup produces a `Path` the next layer
    // of inference can index — the unblocking pattern for
    // method-chain-constructor receiver tracing.
    use super::support::FlatBindings;
    use crate::adapters::analyzers::architecture::call_parity_rule::local_symbols::FileScope;
    use crate::adapters::analyzers::architecture::call_parity_rule::type_infer::{
        infer_type, InferContext, WorkspaceTypeIndex,
    };
    use crate::adapters::shared::use_tree::ScopedAliasMap;
    use std::collections::{HashMap, HashSet};

    let mut index = WorkspaceTypeIndex::new();
    index.insert_struct_field(
        "crate::app::Session",
        "id",
        CanonicalType::path(["crate", "app", "Id"]),
    );
    let mut bindings = FlatBindings::new();
    bindings.insert(
        "res",
        CanonicalType::Result(Box::new(CanonicalType::path(["crate", "app", "Session"]))),
    );
    let alias_map = HashMap::new();
    let aliases_per_scope = ScopedAliasMap::new();
    let local_symbols = HashSet::new();
    let local_decl_scopes = HashMap::new();
    let crate_roots = HashSet::new();
    let ctx = InferContext {
        file: &FileScope {
            path: "src/app/test.rs",
            alias_map: &alias_map,
            aliases_per_scope: &aliases_per_scope,
            local_symbols: &local_symbols,
            local_decl_scopes: &local_decl_scopes,
            crate_root_modules: &crate_roots,
            workspace_module_paths: None,
        },
        mod_stack: &[],
        generic_params: None,
        workspace: &index,
        bindings: &bindings,
        self_type: None,
        workspace_files: None,
        reexports: None,
    };
    let expr: syn::Expr = syn::parse_str("res.unwrap().id").expect("parse");
    let t = infer_type(&expr, &ctx).expect("chain resolved");
    assert_eq!(t, CanonicalType::path(["crate", "app", "Id"]));
}

// ── Future<Output = T> ──────────────────────────────────────────

/// A future is unwrapped by `.await`, not by a method: `.boxed()` and the
/// like stay unresolved.
#[test]
fn test_future_methods_stay_unresolved() {
    let fut = CanonicalType::Future(Box::new(t()));
    for method in ["boxed", "shared", "map", "poll"] {
        assert_eq!(combinator_return(&fut, method), None, "{method}");
    }
}
