//! A run over one file finds the same too-long functions in it as a run over
//! its package (#84). Until 1.12.0 a function without logic got no metrics,
//! and a file alone sees a call into another file as no own call, so a long
//! function that only calls elsewhere went unmeasured.

use std::process::Command;

/// A long function whose only calls go to another file, and a short one.
const CALLER: &str = "use crate::steps::step;

pub fn long_caller() {
    step(1);
    step(2);
    step(3);
    step(4);
    step(5);
    step(6);
}

pub fn short_caller() {
    step(7);
}
";

const STEPS: &str = "pub fn step(n: u8) -> u8 {
    n
}
";

/// Each LONG_FN line, place and function, as `--findings` prints it.
fn long_functions(dir: &std::path::Path, target: &str) -> Vec<String> {
    let output = Command::new(env!("CARGO_BIN_EXE_rustqual"))
        .args([target, "--findings"])
        .current_dir(dir)
        .output()
        .expect("rustqual runs");
    let text = String::from_utf8_lossy(&output.stdout);
    let mut found: Vec<String> = text
        .lines()
        .filter(|line| line.contains("LONG_FN"))
        .map(|line| line.trim().to_string())
        .collect();
    found.sort();
    found
}

#[test]
fn one_file_finds_the_long_functions_its_package_run_finds() {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    let files = [
        ("src/lib.rs", "pub mod caller;\npub mod steps;\n"),
        ("src/caller.rs", CALLER),
        ("src/steps.rs", STEPS),
        ("rustqual.toml", "[complexity]\nmax_function_lines = 5\n"),
    ];
    for (path, text) in files {
        std::fs::write(dir.path().join(path), text).unwrap();
    }
    let package = long_functions(dir.path(), ".");
    assert_eq!(package.len(), 1, "the package run finds it: {package:?}");
    assert!(package[0].starts_with("src/caller.rs:3:8 "), "{package:?}");
    assert!(package[0].ends_with("in long_caller"), "{package:?}");
    assert_eq!(long_functions(dir.path(), "src/caller.rs"), package);
    assert_eq!(long_functions(dir.path(), "./src/caller.rs"), package);
}
