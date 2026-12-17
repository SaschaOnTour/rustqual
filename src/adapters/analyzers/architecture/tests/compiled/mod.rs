pub(super) use crate::adapters::analyzers::architecture::compiled::*;
pub(super) use crate::adapters::analyzers::architecture::forbidden_rule::CompiledForbiddenRule;
pub(super) use crate::adapters::analyzers::architecture::layer_rule::{
    LayerDefinitions, UnmatchedBehavior,
};
pub(super) use crate::config::architecture::{
    ArchitectureLayersConfig, CallParityConfig, ForbiddenRule, LayerPathsConfig,
    ReexportPointsConfig,
};
pub(super) use crate::config::ArchitectureConfig;
pub(super) use globset::{Glob, GlobMatcher, GlobSet, GlobSetBuilder};
pub(super) use std::collections::HashMap;

pub(super) fn layer_def(path: &str) -> LayerPathsConfig {
    LayerPathsConfig {
        paths: vec![path.to_string()],
    }
}

pub(super) fn cfg_with_layers(layers: &[(&str, &str)]) -> ArchitectureConfig {
    let order = layers.iter().map(|(n, _)| n.to_string()).collect();
    let definitions = layers
        .iter()
        .map(|(n, p)| (n.to_string(), layer_def(p)))
        .collect();
    ArchitectureConfig {
        enabled: true,
        layers: ArchitectureLayersConfig {
            order,
            unmatched_behavior: "composition_root".to_string(),
            definitions,
        },
        reexport_points: ReexportPointsConfig {
            paths: vec!["src/lib.rs".to_string()],
        },
        external_crates: HashMap::new(),
        forbidden_rules: Vec::new(),
        patterns: Vec::new(),
        trait_contracts: Vec::new(),
        call_parity: None,
    }
}

pub(super) fn minimal_cfg() -> ArchitectureConfig {
    cfg_with_layers(&[("domain", "src/domain/**"), ("adapter", "src/adapters/**")])
}

/// 3-layer fixture for call_parity tests: application + cli + mcp.
pub(super) fn call_parity_cfg() -> ArchitectureConfig {
    cfg_with_layers(&[
        ("application", "src/application/**"),
        ("cli", "src/cli/**"),
        ("mcp", "src/mcp/**"),
    ])
}

pub(super) fn minimal_call_parity() -> CallParityConfig {
    CallParityConfig {
        adapters: vec!["cli".to_string(), "mcp".to_string()],
        target: "application".to_string(),
        call_depth: 3,
        exclude_targets: Vec::new(),
        transparent_wrappers: Vec::new(),
        transparent_macros: Vec::new(),
        promoted_attributes: Vec::new(),
        single_touchpoint: crate::config::architecture::SingleTouchpointMode::default(),
    }
}

/// Compile the minimal call-parity config after `mutate` broke it, and
/// return the resulting compile error.
pub(super) fn call_parity_error(mutate: impl FnOnce(&mut CallParityConfig)) -> String {
    let mut cfg = call_parity_cfg();
    let mut cp = minimal_call_parity();
    mutate(&mut cp);
    cfg.call_parity = Some(cp);
    compile_architecture(&cfg).unwrap_err()
}

pub(super) fn layers_for_crate_path() -> LayerDefinitions {
    // Four layers covering typical adapter / application / infrastructure
    // boundaries. Rank ordering: domain=0, application=1, cli=2, mcp=3.
    let defs = vec![
        ("domain".to_string(), globset_for(&["src/domain/**"])),
        (
            "application".to_string(),
            globset_for(&["src/application/**"]),
        ),
        ("cli".to_string(), globset_for(&["src/cli/**"])),
        ("mcp".to_string(), globset_for(&["src/mcp/**"])),
    ];
    LayerDefinitions::new(
        vec![
            "domain".to_string(),
            "application".to_string(),
            "cli".to_string(),
            "mcp".to_string(),
        ],
        defs,
    )
}

pub(super) fn globset_for(patterns: &[&str]) -> GlobSet {
    let mut b = GlobSetBuilder::new();
    for p in patterns {
        b.add(Glob::new(p).unwrap());
    }
    b.build().unwrap()
}

mod call_parity;
mod config;
mod crate_paths;
