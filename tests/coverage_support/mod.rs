//! What the coverage integration tests share: a run over one `src/lib.rs`
//! with a coverage report, and an `llvm-cov` JSON export written for it.

use std::process::Command;

/// The tq findings of a run over `lib` with `report`, as (kind, function).
pub fn tq_findings(lib: &str, report: &str) -> Vec<(String, String)> {
    let dir = tempfile::Builder::new().prefix("test_").tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), lib).unwrap();
    std::fs::write(
        dir.path().join("rustqual.toml"),
        "[duplicates]\nenabled = false\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("lcov.info"), report).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_rustqual"))
        .args([
            ".",
            "--no-fail",
            "--format",
            "json",
            "--coverage",
            "lcov.info",
        ])
        .current_dir(dir.path())
        .output()
        .expect("rustqual runs");
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let warnings = json["tq_warnings"].as_array().cloned().unwrap_or_default();
    let mut found: Vec<(String, String)> = warnings
        .iter()
        .map(|w| {
            let field = |k: &str| w[k].as_str().unwrap().to_string();
            (field("kind"), field("function_name"))
        })
        .collect();
    found.sort();
    found
}

/// An `llvm-cov` JSON export of `src/lib.rs`: each function as
/// `(symbol, line, 1-based column, hits)` where its header starts, each
/// line as `(line, hits)`, no other line mapped.
pub fn json_report(functions: &[(&str, usize, usize, u64)], lines: &[(usize, u64)]) -> String {
    let function = |(name, line, column, count): &(&str, usize, usize, u64)| {
        format!(
            r#"{{"name":"{name}","count":{count},"filenames":["src/lib.rs"],"regions":[[{line},{column},{line},{},{count},0,0,0]]}}"#,
            column + 1
        )
    };
    let segment = |(line, count): &(usize, u64)| {
        format!("[{line},1,{count},true,true,false],[{line},999,0,false,false,false]")
    };
    let functions: Vec<String> = functions.iter().map(function).collect();
    let segments: Vec<String> = lines.iter().map(segment).collect();
    format!(
        r#"{{"data":[{{"files":[{{"filename":"src/lib.rs","segments":[{}]}}],"functions":[{}]}}]}}"#,
        segments.join(","),
        functions.join(",")
    )
}

/// The findings `list` as sorted (kind, function) pairs.
pub fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = list
        .iter()
        .map(|(k, f)| (k.to_string(), f.to_string()))
        .collect();
    out.sort();
    out
}
