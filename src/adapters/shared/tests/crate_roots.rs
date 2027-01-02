//! Which files are crate roots: what `cargo metadata` says for the files of
//! a package it lists, the path rules for the rest.

use crate::adapters::shared::crate_roots::{CrateRootKind, CrateRoots};
use crate::adapters::source::cargo_metadata::{
    CargoPackage, CargoTarget, CargoTargets, TargetKind,
};

fn listed(dir: &str, targets: &[(TargetKind, &str)]) -> CargoPackage {
    let target = |(kind, root): &(TargetKind, &str)| CargoTarget {
        kind: *kind,
        root: root.to_string(),
        name: "probe".to_string(),
        dead_code: None,
    };
    CargoPackage {
        dir: Some(dir.to_string()),
        targets: targets.iter().map(target).collect(),
        dead_code: None,
    }
}

const FILES: &[&str] = &[
    "src/lib.rs",
    "checks/smoke.rs",
    "tests/input.rs",
    "vendor/dep/src/lib.rs",
    "vendor/dep/tests/it.rs",
];

fn roots() -> CrateRoots {
    let cargo = CargoTargets {
        packages: vec![listed(
            "",
            &[
                (TargetKind::Lib, "src/lib.rs"),
                (TargetKind::Test, "checks/smoke.rs"),
            ],
        )],
        alone: None,
        manifest_dirs: None,
        built_from: Vec::new(),
    };
    CrateRoots::of(FILES.iter().copied(), Some(&cargo))
}

#[test]
fn metadata_decides_for_the_files_of_a_package_it_lists() {
    let roots = roots();
    assert!(roots.is_root("checks/smoke.rs"));
    assert!(roots.is_test_target("checks/smoke.rs"));
    assert!(!roots.is_build_root("checks/smoke.rs"));
    assert!(!roots.is_root("tests/input.rs"), "no target builds it");
    assert!(!roots.is_test_target("tests/input.rs"));
    assert_eq!(roots.root_kind("src/lib.rs"), Some(CrateRootKind::Lib));
    assert!(roots.listed_by_cargo());
}

#[test]
fn the_path_rules_decide_for_a_package_metadata_does_not_list() {
    // A vendored package in no workspace: its own layout says.
    let roots = roots();
    assert!(roots.is_root("vendor/dep/src/lib.rs"));
    assert!(roots.is_test_target("vendor/dep/tests/it.rs"));
    assert_eq!(
        roots.package_of("vendor/dep/tests/it.rs"),
        Some("vendor/dep")
    );
}

#[test]
fn without_metadata_the_path_rules_decide_everywhere() {
    let roots = CrateRoots::of(FILES.iter().copied(), None);
    assert!(!roots.is_root("checks/smoke.rs"));
    assert!(roots.is_root("tests/input.rs"));
    assert!(roots.is_test_target("tests/input.rs"));
    assert!(!roots.listed_by_cargo());
}

#[test]
fn a_listed_library_is_named_by_its_crate_name() {
    let cargo = CargoTargets {
        packages: vec![listed(
            "crates/my-core",
            &[(TargetKind::Lib, "crates/my-core/src/lib.rs")],
        )],
        alone: None,
        manifest_dirs: None,
        built_from: Vec::new(),
    };
    let mut named = CrateRoots::of(["crates/my-core/src/lib.rs"].into_iter(), Some(&cargo))
        .libraries()
        .iter()
        .cloned()
        .collect::<Vec<_>>();
    named.sort();
    assert_eq!(
        named,
        ["probe"],
        "cargo names it; its directory names nothing"
    );
}

#[test]
fn a_library_the_path_rules_find_is_named_by_its_directory() {
    let roots = CrateRoots::of(["crates/core/src/lib.rs"].into_iter(), None);
    assert_eq!(roots.libraries().iter().collect::<Vec<_>>(), ["core"]);
}
