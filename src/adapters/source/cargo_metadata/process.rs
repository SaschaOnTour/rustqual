//! Running `cargo metadata` and finding the manifest it reads.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long `cargo metadata` may take before the run goes on without it.
const DEADLINE: Duration = Duration::from_secs(30);

/// How often the run looks whether cargo has finished.
const POLL: Duration = Duration::from_millis(20);

/// The message of a failed step of the run.
/// Trivial: formatting.
pub(super) fn failed(error: impl std::fmt::Display) -> String {
    format!("cargo metadata: {error}")
}

/// The nearest `Cargo.toml` at or above `root` (a file's directory for a
/// file). The first one that stands there decides: one that is no regular
/// file, through links, is an error, not read (a pipe would block cargo).
/// Operation: ancestor scan.
pub(super) fn manifest_above(root: &Path) -> Result<PathBuf, String> {
    let absolute = std::path::absolute(root).map_err(failed)?;
    let start = match absolute.is_file() {
        true => absolute.parent().unwrap_or(&absolute).to_path_buf(),
        false => absolute,
    };
    let candidates = start.ancestors().map(|dir| dir.join("Cargo.toml"));
    let mut standing = candidates.filter(|manifest| std::fs::symlink_metadata(manifest).is_ok());
    let manifest = standing.next().ok_or(super::NO_MANIFEST)?;
    match manifest.is_file() {
        true => Ok(manifest),
        false => Err(failed(format!("{} is no regular file", manifest.display()))),
    }
}

/// Run `cargo metadata --no-deps --offline` on `manifest`, from a neutral
/// directory (no project toolchain file installs anything), with a
/// deadline; its standard output.
/// Operation: process handling.
pub(super) fn run_cargo(manifest: &Path) -> Result<Vec<u8>, String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut child = Command::new(cargo)
        .args([
            "metadata",
            "--no-deps",
            "--offline",
            "--format-version",
            "1",
        ])
        .arg("--manifest-path")
        .arg(manifest)
        .current_dir(std::env::temp_dir())
        .env("RUSTUP_AUTO_INSTALL", "0")
        .env("CARGO_TERM_COLOR", "never")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    let mut stdout = child.stdout.take().ok_or("cargo metadata: no output")?;
    let mut stderr = child.stderr.take().ok_or("cargo metadata: no output")?;
    let read_out = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes).map(|_| bytes)
    });
    let read_err = std::thread::spawn(move || {
        let mut text = String::new();
        stderr.read_to_string(&mut text).map(|_| text)
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait().map_err(failed)? {
            Some(status) => break status,
            None if started.elapsed() > DEADLINE => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("cargo metadata took too long".to_string());
            }
            None => std::thread::sleep(POLL),
        }
    };
    let out = read_out
        .join()
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    let err = read_err
        .join()
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    match status.success() {
        true => Ok(out),
        false => Err(format!("cargo metadata failed: {}", err.trim())),
    }
}
