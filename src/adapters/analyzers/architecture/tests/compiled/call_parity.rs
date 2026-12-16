use super::*;

// ── Call-Parity compile/validation (Task 0) ───────────────────

#[test]
fn compile_call_parity_none_yields_none() {
    let c = compile_architecture(&call_parity_cfg()).expect("compile");
    assert!(c.call_parity.is_none());
}

#[test]
fn compile_call_parity_links_layer_refs() {
    let mut cfg = call_parity_cfg();
    cfg.call_parity = Some(minimal_call_parity());
    let c = compile_architecture(&cfg).expect("compile");
    let cp = c.call_parity.expect("call_parity compiled");
    assert_eq!(cp.adapters, vec!["cli".to_string(), "mcp".to_string()]);
    assert_eq!(cp.target, "application");
    assert_eq!(cp.call_depth, 3);
    assert!(cp.exclude_targets.is_empty());
}

#[test]
fn compile_call_parity_rejects_unknown_adapter_layer() {
    let err = call_parity_error(|cp| cp.adapters.push("ghost".to_string()));
    assert!(err.contains("ghost"), "err = {err}");
    assert!(err.to_lowercase().contains("layer"), "err = {err}");
}

#[test]
fn compile_call_parity_rejects_unknown_target_layer() {
    let err = call_parity_error(|cp| cp.target = "ghost".to_string());
    assert!(err.contains("ghost"), "err = {err}");
}

#[test]
fn compile_call_parity_rejects_empty_adapters() {
    let err = call_parity_error(|cp| cp.adapters.clear());
    assert!(
        err.to_lowercase().contains("non-empty") || err.to_lowercase().contains("empty"),
        "err = {err}"
    );
}

#[test]
fn compile_call_parity_rejects_target_in_adapters() {
    let err = call_parity_error(|cp| cp.adapters.push("application".to_string())); // same as target
    assert!(err.to_lowercase().contains("target"), "err = {err}");
}

#[test]
fn compile_call_parity_rejects_duplicate_adapters() {
    let err = call_parity_error(|cp| cp.adapters = vec!["cli".to_string(), "cli".to_string()]);
    assert!(
        err.to_lowercase().contains("duplicate") || err.to_lowercase().contains("disjoint"),
        "err = {err}"
    );
}

#[test]
fn compile_call_parity_rejects_out_of_range_call_depth() {
    // call_depth must be within [1, 10]: both the lower bound (0) and an
    // above-ceiling value (11) are rejected with a `call_depth` error.
    for (label, call_depth) in [("zero", 0), ("too large", 11)] {
        let err = call_parity_error(|cp| cp.call_depth = call_depth);
        assert!(
            err.to_lowercase().contains("call_depth"),
            "case {label}: err = {err}"
        );
    }
}

#[test]
fn compile_call_parity_accepts_exclude_targets() {
    let mut cfg = call_parity_cfg();
    let mut cp = minimal_call_parity();
    cp.exclude_targets = vec![
        "application::setup::*".to_string(),
        "application::mcp::*".to_string(),
    ];
    cfg.call_parity = Some(cp);
    let c = compile_architecture(&cfg).expect("compile");
    let compiled_cp = c.call_parity.unwrap();
    assert!(compiled_cp
        .exclude_targets
        .is_match("application::setup::run"));
    assert!(compiled_cp
        .exclude_targets
        .is_match("application::mcp::dispatch"));
    assert!(!compiled_cp
        .exclude_targets
        .is_match("application::stats::get"));
}

#[test]
fn compile_call_parity_rejects_invalid_exclude_glob() {
    let err = call_parity_error(|cp| cp.exclude_targets = vec!["[".to_string()]); // malformed glob
    assert!(
        err.to_lowercase().contains("exclude_targets"),
        "err = {err}"
    );
}

#[test]
fn compile_call_parity_normalises_transparent_wrappers() {
    // Resolver lookups are keyed on the bare type ident, so config
    // values may include path prefixes (`axum::extract::State`) and
    // generic suffixes (`State<T>`); both must reduce to `State`.
    let mut cfg = call_parity_cfg();
    let mut cp = minimal_call_parity();
    cp.transparent_wrappers = vec![
        "  State  ".to_string(),
        "axum::extract::Extension".to_string(),
        "Json<T>".to_string(),
        "actix_web::web::Data<DbPool>".to_string(),
        // Path-qualified generic arg: the `::` lives inside the
        // generic, so naive last-`::`-split picks `Db>` instead of
        // `State`. Must strip `<…>` before splitting.
        "axum::extract::State<crate::app::Db>".to_string(),
        // Whitespace before `<` survives the split; must trim again.
        "Json <Body>".to_string(),
    ];
    cfg.call_parity = Some(cp);
    let c = compile_architecture(&cfg).expect("compile");
    let wrappers = c.call_parity.unwrap().transparent_wrappers;
    assert!(wrappers.contains("State"), "wrappers = {wrappers:?}");
    assert!(wrappers.contains("Extension"), "wrappers = {wrappers:?}");
    assert!(wrappers.contains("Json"), "wrappers = {wrappers:?}");
    assert!(wrappers.contains("Data"), "wrappers = {wrappers:?}");
    // No leftover entries with `<` or whitespace.
    for w in &wrappers {
        assert!(
            !w.contains('<') && w == w.trim(),
            "wrapper key not normalised: {w:?}"
        );
    }
}
