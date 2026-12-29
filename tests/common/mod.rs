//! What the integration tests share: a run of the binary over a project
//! written for the test.

use std::process::Command;

/// The standard output of rustqual over a project of `files` (path, text),
/// run on its root with `args`.
pub fn run_over(files: &[(&str, &str)], args: &[&str]) -> String {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    for (path, text) in files {
        let path = dir.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_rustqual"))
        .arg(".")
        .args(args)
        .current_dir(dir.path())
        .output()
        .expect("rustqual runs");
    String::from_utf8(output.stdout).unwrap()
}
