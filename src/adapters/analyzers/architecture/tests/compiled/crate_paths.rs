use super::*;

// ── LayerDefinitions::layer_of_crate_path (Task 2) ──────────────

#[test]
fn test_layer_of_crate_path_matches_inner_layer() {
    let layers = layers_for_crate_path();
    // `crate::application::stats::get_stats` should resolve via file
    // candidate `src/application/stats.rs` or `src/application/stats/mod.rs`.
    assert_eq!(
        layers.layer_of_crate_path("crate::application::stats::get_stats"),
        Some("application"),
        "application target must be recognised"
    );
    assert_eq!(
        layers.layer_of_crate_path("crate::cli::handlers::cmd_stats"),
        Some("cli"),
    );
    assert_eq!(
        layers.layer_of_crate_path("crate::mcp::handlers::handle_stats"),
        Some("mcp"),
    );
}

#[test]
fn test_layer_of_crate_path_returns_none_for_method_and_bare() {
    let layers = layers_for_crate_path();
    assert_eq!(layers.layer_of_crate_path("<method>:search"), None);
    assert_eq!(layers.layer_of_crate_path("<bare>:Box::new"), None);
    assert_eq!(layers.layer_of_crate_path("<bare>:foo"), None);
}

#[test]
fn test_layer_of_crate_path_returns_none_for_unmapped() {
    let layers = layers_for_crate_path();
    // No layer covers `src/unmatched/**`.
    assert_eq!(layers.layer_of_crate_path("crate::unmatched::helper"), None);
}

#[test]
fn test_layer_of_crate_path_handles_mod_rs_and_bare_rs() {
    // Synthesising candidate paths must try both `src/x/y.rs` and
    // `src/x/y/mod.rs` — otherwise a layer defined as `src/cli/**` would
    // miss `crate::cli` (which points at `src/cli/mod.rs`).
    let layers = layers_for_crate_path();
    assert_eq!(
        layers.layer_of_crate_path("crate::cli::CliSession"),
        Some("cli"),
    );
    assert_eq!(
        layers.layer_of_crate_path("crate::cli"),
        Some("cli"),
        "cli root module itself must resolve to cli layer"
    );
}

#[test]
fn test_layer_of_crate_path_picks_first_match() {
    // Two layers both matching — order (rank) decides; first in the
    // `definitions` list wins. Building in [domain=src/**, cli=src/cli/**]
    // order forces `src/cli/handler.rs` to resolve to domain (greedy).
    let defs = vec![
        ("wide".to_string(), globset_for(&["src/**"])),
        ("narrow".to_string(), globset_for(&["src/cli/**"])),
    ];
    let layers = LayerDefinitions::new(vec!["wide".to_string(), "narrow".to_string()], defs);
    assert_eq!(
        layers.layer_of_crate_path("crate::cli::handler::foo"),
        Some("wide"),
        "first matching layer wins, same semantics as layer_for_file"
    );
}

#[test]
fn test_layer_of_crate_path_rejects_non_crate_prefix() {
    let layers = layers_for_crate_path();
    // Non-crate-rooted input (should never happen — canonical targets
    // always start with `crate::` when they're resolvable).
    assert_eq!(layers.layer_of_crate_path("std::fs::read"), None);
    assert_eq!(layers.layer_of_crate_path(""), None);
}

#[test]
fn test_layer_of_crate_path_resolves_crate_root_items() {
    // `crate::run` can target a fn declared directly in `src/lib.rs` or
    // `src/main.rs`. Without a crate-root fallback, Check A would
    // false-positive "no delegation" when an adapter calls such a fn.
    let defs = vec![
        (
            "root".to_string(),
            globset_for(&["src/lib.rs", "src/main.rs"]),
        ),
        ("adapter".to_string(), globset_for(&["src/cli/**"])),
    ];
    let layers = LayerDefinitions::new(vec!["root".to_string(), "adapter".to_string()], defs);
    assert_eq!(
        layers.layer_of_crate_path("crate::run"),
        Some("root"),
        "crate-root single-segment path must resolve to lib/main's layer"
    );
}

#[test]
fn build_transparent_macros_unions_defaults_and_user() {
    use crate::adapters::analyzers::architecture::compiled::build_transparent_macros;
    let set = build_transparent_macros(&["my_crate::custom_macro".to_string(), "  ".to_string()]);
    assert!(set.contains("instrument"), "a default is present");
    assert!(
        set.contains("custom_macro"),
        "user macro's last segment added"
    );
    // A blank/whitespace user entry trims to empty and is filtered out (`!is_empty`).
    assert!(!set.contains(""), "empty entries filtered: {set:?}");
}

#[test]
fn is_exact_crate_key_accepts_alnum_underscore_only() {
    use crate::adapters::analyzers::architecture::compiled::is_exact_crate_key;
    assert!(
        is_exact_crate_key("foo_bar2"),
        "alnum + underscore is exact"
    );
    assert!(!is_exact_crate_key("foo-bar"), "hyphen → not exact (glob)");
    assert!(!is_exact_crate_key(""), "empty → not exact");
}

#[test]
fn compile_includes_trait_contracts() {
    use crate::config::architecture::TraitContract;
    let mut cfg = cfg_with_layers(&[("domain", "src/domain/**")]);
    cfg.trait_contracts = vec![TraitContract {
        name: "no_async".into(),
        scope: "src/ports/**".into(),
        receiver_may_be: None,
        required_param_type_contains: None,
        forbidden_return_type_contains: None,
        forbidden_error_variant_contains: None,
        error_types: None,
        methods_must_be_async: Some(false),
        must_be_object_safe: None,
        required_supertraits_contain: None,
    }];
    let compiled = compile_architecture(&cfg).expect("compile");
    assert_eq!(
        compiled.trait_contracts.len(),
        1,
        "the trait contract is compiled (pins compile_trait_contracts != Ok(vec![]))"
    );
}
