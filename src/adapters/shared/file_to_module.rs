/// Convert a file path to its top-level module name.
/// Operation: string manipulation logic, no own calls.
///
/// Examples:
/// - `main.rs` → `main`
/// - `config/mod.rs` → `config`
/// - `analyzer/types.rs` → `analyzer`
/// - `src/pipeline.rs` → `pipeline`
/// - `/abs/proj/src/checks.rs`, `../proj/src/checks.rs` → `checks`: a file
///   named from outside the analysis root (a run over one file) counts from
///   its last `src/`, or is its own module.
pub fn file_to_module(file_path: &str) -> String {
    let path = crate::adapters::source::filesystem::slashed_text(file_path);
    let outside = path.starts_with('/') || path.starts_with("../");
    let inner = |p: &str| match p.rsplit_once("/src/") {
        Some((_, rest)) => rest.to_string(),
        None => p.rsplit('/').next().unwrap_or(p).to_string(),
    };
    let path = if outside { inner(&path) } else { path };
    let stripped = path.strip_prefix("src/").unwrap_or(&path);
    if let Some(slash_pos) = stripped.find('/') {
        stripped[..slash_pos].to_string()
    } else {
        stripped.strip_suffix(".rs").unwrap_or(stripped).to_string()
    }
}
