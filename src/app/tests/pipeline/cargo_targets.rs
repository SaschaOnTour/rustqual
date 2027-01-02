//! What the crate targets `cargo metadata` gives change: a test target
//! outside `tests/`, a `tests/` file no target builds, a `[lints]` level.

use std::sync::Arc;

use super::parsed;
use crate::adapters::source::cargo_metadata::{
    CargoPackage, CargoTarget, CargoTargets, TargetKind,
};
use crate::app::pipeline::run_analysis;
use crate::config::Config;
use crate::domain::findings::DryFindingKind;

fn target(kind: TargetKind, root: &str) -> CargoTarget {
    CargoTarget {
        kind,
        root: root.to_string(),
        name: "probe".to_string(),
        dead_code: None,
    }
}

/// A package in `dir` with `targets`.
fn package_in(dir: &str, targets: Vec<CargoTarget>) -> CargoPackage {
    CargoPackage {
        dir: Some(dir.to_string()),
        targets,
        dead_code: None,
    }
}

/// One package at the root with `targets`, and its `[lints]` level.
fn package(targets: Vec<CargoTarget>, dead_code: Option<&str>) -> CargoTargets {
    CargoTargets {
        packages: vec![CargoPackage {
            dir: Some(String::new()),
            // The reader gives each target the level of its package.
            targets: targets
                .into_iter()
                .map(|t| CargoTarget {
                    dead_code: dead_code.map(str::to_string),
                    ..t
                })
                .collect(),
            dead_code: dead_code.map(str::to_string),
        }],
        alone: None,
        manifest_dirs: None,
        built_from: Vec::new(),
    }
}

/// The dead-code findings of `files`, as (name, kind), with `cargo` as the
/// targets, or the path rules.
pub(super) fn dead(
    files: &[(&str, &str)],
    cargo: Option<CargoTargets>,
) -> Vec<(String, DryFindingKind)> {
    let mut config = Config::default();
    config.cargo = cargo.map(Arc::new);
    let result = run_analysis(parsed(files), &config);
    let dead = result.findings.dry.into_iter().filter(|f| {
        matches!(
            f.kind,
            DryFindingKind::DeadCodeUncalled | DryFindingKind::DeadCodeTestOnly
        )
    });
    let mut found: Vec<_> = dead
        .map(|f| (f.function().unwrap_or_default().to_string(), f.kind))
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

const LIB: (&str, &str) = ("src/lib.rs", "// qual:api\npub fn run() -> u8 { 1 }");

#[test]
fn a_test_target_outside_tests_is_test_code() {
    // `[[test]] path = "checks/smoke.rs"`: its helper is test code, used by
    // its test. The path rules take the file for production code nothing
    // mounts, whose test calls the helper from production.
    let smoke =
        "fn helper() -> u8 { probe::run() }\n#[test] fn smoke() { assert_eq!(helper(), 1); }";
    let files = [LIB, ("checks/smoke.rs", smoke)];
    let targets = vec![
        target(TargetKind::Lib, "src/lib.rs"),
        target(TargetKind::Test, "checks/smoke.rs"),
    ];
    assert_eq!(dead(&files, Some(package(targets, None))), []);
    assert!(names_by_paths(&files).contains(&"helper".to_string()));
}

/// The names the path rules report dead among `files`.
fn names_by_paths(files: &[(&str, &str)]) -> Vec<String> {
    dead(files, None)
        .into_iter()
        .map(|(name, _)| name)
        .collect()
}

#[test]
fn a_tests_file_no_target_builds_is_a_fixture() {
    // `autotests = false` without a `[[test]]` for it: nothing builds
    // `tests/input.rs`, so nothing in it is judged. The path rules take it
    // for a test target, whose unused helper is dead.
    let input = "fn unused() {}\n#[test] fn t() {}";
    let files = [LIB, ("tests/input.rs", input)];
    assert_eq!(names_by_paths(&files), ["unused"]);
    let targets = vec![target(TargetKind::Lib, "src/lib.rs")];
    assert_eq!(dead(&files, Some(package(targets, None))), []);
}

#[test]
fn a_package_lint_level_excuses_its_dead_code() {
    let files = [LIB, ("src/inner.rs", "fn unused() {}")];
    let lib = [
        (LIB.0, "mod inner;\n// qual:api\npub fn run() -> u8 { 1 }"),
        files[1],
    ];
    let targets = || vec![target(TargetKind::Lib, "src/lib.rs")];
    assert_eq!(dead(&lib, Some(package(targets(), Some("warn")))).len(), 1);
    assert_eq!(dead(&lib, Some(package(targets(), Some("allow")))), []);
    assert_eq!(dead(&lib, Some(package(targets(), Some("expect")))), []);
    // `forbid` reports, as rustc does.
    assert_eq!(
        dead(&lib, Some(package(targets(), Some("forbid")))).len(),
        1
    );
}

/// The lines of the stale markers of `files`, with `cargo` as the targets.
fn stale(files: &[(&str, &str)], cargo: Option<CargoTargets>) -> Vec<(String, usize)> {
    let mut config = Config::default();
    config.cargo = cargo.map(Arc::new);
    let result = run_analysis(parsed(files), &config);
    let orphans = result.findings.orphan_suppressions.iter();
    orphans.map(|o| (o.file.clone(), o.line)).collect()
}

#[test]
fn a_library_at_another_path_is_walked_from_there() {
    // `[lib] path = "lib/mod.rs"`: a public function of its private module
    // is nameable from nowhere, so `qual:api` excuses nothing there. The
    // path rules see no crate root, take every file as nameable, and cannot
    // tell.
    let root = "mod hidden;\n// qual:api\npub fn run() -> u8 { 1 }";
    let hidden = "// qual:api\npub fn inner() -> u8 { 1 }";
    let files = [("lib/mod.rs", root), ("lib/hidden.rs", hidden)];
    assert_eq!(stale(&files, None), []);
    let targets = vec![target(TargetKind::Lib, "lib/mod.rs")];
    let found = stale(&files, Some(package(targets, None)));
    assert_eq!(found, [("lib/hidden.rs".to_string(), 1)]);
}

#[test]
fn a_binary_another_package_mounts_is_a_target() {
    // The case `mounts::a_binary_root_only_another_package_mounts_is_test_code_known_limit`
    // pins without metadata: with it, `app/src/main.rs` is a binary of a
    // listed package, so what it calls is used by production.
    let files = [
        ("app/src/lib.rs", "pub fn real() {}"),
        ("app/src/main.rs", "mod cli;\nfn main() { cli::run(); app::real() }"),
        ("app/src/cli.rs", "pub fn run() {}"),
        ("it/src/lib.rs", ""),
        (
            "it/tests/t.rs",
            "#[allow(dead_code)]\n#[path = \"../../app/src/main.rs\"]\nmod app_main;\n#[test] fn t() { app::real() }",
        ),
    ];
    let app = vec![
        target(TargetKind::Lib, "app/src/lib.rs"),
        target(TargetKind::Bin, "app/src/main.rs"),
    ];
    let it = vec![
        target(TargetKind::Lib, "it/src/lib.rs"),
        target(TargetKind::Test, "it/tests/t.rs"),
    ];
    let cargo = CargoTargets {
        packages: vec![package_in("app", app), package_in("it", it)],
        alone: None,
        manifest_dirs: None,
        built_from: Vec::new(),
    };
    assert_eq!(dead(&files, Some(cargo)), []);
}

#[test]
fn a_target_cargo_lists_under_tests_is_the_target_it_is() {
    let files = [LIB, ("tests/tools/app.rs", "fn orphan() {}\nfn main() {}")];
    let cargo = package(
        vec![
            target(TargetKind::Lib, "src/lib.rs"),
            target(TargetKind::Bin, "tests/tools/app.rs"),
        ],
        None,
    );
    let names: Vec<String> = dead(&files, Some(cargo))
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert_eq!(names, ["orphan"]);
    // By the path rules it is a fixture, judged by no one.
    assert!(dead(&files, None).is_empty());
}

#[test]
fn a_build_script_has_no_test_build() {
    let files = [
        LIB,
        ("build.rs", "#[cfg(test)] fn ghost() {}\nfn main() {}"),
    ];
    let cargo = package(
        vec![
            target(TargetKind::Lib, "src/lib.rs"),
            target(TargetKind::BuildScript, "build.rs"),
        ],
        None,
    );
    assert!(dead(&files, Some(cargo)).is_empty());
}

#[test]
fn a_target_cargo_lists_invents_no_package_by_its_path() {
    // `[[test]] path = "checks/src/lib.rs"`: a test target of the root
    // package, no package `checks`; its helper runs, and the package's
    // `[lints]` are its own.
    let files = [
        (
            "src/lib.rs",
            "pub fn compute() {}\n// qual:api\npub fn work() { compute() }",
        ),
        (
            "checks/src/lib.rs",
            "fn missed() {}\nfn helper() { probe::compute(); }\n#[test] fn ok() { helper(); }",
        ),
    ];
    let targets = || {
        vec![
            target(TargetKind::Lib, "src/lib.rs"),
            target(TargetKind::Test, "checks/src/lib.rs"),
        ]
    };
    let found = dead(&files, Some(package(targets(), None)));
    assert_eq!(
        found,
        [("missed".to_string(), DryFindingKind::DeadCodeUncalled)]
    );
    assert!(dead(&files, Some(package(targets(), Some("allow")))).is_empty());
    // A `main.rs` or `bin/z.rs` beside it makes no package `checks` either,
    // where no manifest stands there.
    for (beside, text) in [
        ("checks/src/main.rs", "fn main() {}"),
        ("checks/src/bin/z.rs", "fn main() {}"),
    ] {
        let mut files = files.to_vec();
        files.push((beside, text));
        let known = |dead_code| {
            let mut cargo = package(targets(), dead_code);
            cargo.manifest_dirs = Some([String::new()].into());
            Some(cargo)
        };
        let found = dead(&files, known(None));
        let missed = ("missed".to_string(), DryFindingKind::DeadCodeUncalled);
        assert_eq!(found, [missed], "{beside}");
        assert!(dead(&files, known(Some("allow"))).is_empty(), "{beside}");
    }
}

#[test]
fn a_binary_cargo_lists_in_tests_is_production_code() {
    // `[[bin]] path = "tests/tools/app.rs"`: its `main` calls `compute` as
    // production code, not as a test.
    let files = [
        ("src/lib.rs", "pub fn compute() {}"),
        ("tests/tools/app.rs", "fn main() { probe::compute(); }"),
    ];
    let targets = vec![
        target(TargetKind::Lib, "src/lib.rs"),
        target(TargetKind::Bin, "tests/tools/app.rs"),
    ];
    assert!(dead(&files, Some(package(targets, None))).is_empty());
}

#[test]
fn one_file_given_by_any_name_is_placed_in_its_package() {
    // `autotests = false`, no test target: `tests/smoke.rs` is a fixture,
    // however the run over it names it.
    for name in ["tests/smoke.rs", "/work/single/tests/smoke.rs"] {
        let files = [(name, "fn missed() {}\nstruct Ghost;")];
        let mut cargo = package(vec![], None);
        cargo.alone = Some((name.to_string(), "tests/smoke.rs".to_string()));
        assert!(dead(&files, Some(cargo)).is_empty(), "{name}");
    }
}
