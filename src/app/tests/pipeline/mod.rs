//! Tests for `app::pipeline` and the collection / suppression / counting steps
//! around it, split by topic. Helpers used by more than one sub-module live here.

use crate::app::pipeline::run_analysis;
use crate::config::Config;
use crate::report::AnalysisResult;

mod alias_markers;
mod components;
mod coupling;
mod file_collection;
mod implicit_reach;
mod macro_bodies_and_markers;
mod marker_windows;
mod markers_in_test_files;
mod own_macro_reach;
mod run_analysis;
mod suppression_collection;
mod suppression_counting;
mod test_reach;
mod tests_without_sut;
mod value_uses;
mod value_uses_and_markers;

fn test_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("rustqual_test_")
        .tempdir()
        .unwrap()
}

/// Run the analysis, under the default config, over `code` as the only file.
pub(super) fn analysed_as(path: &str, code: &str) -> AnalysisResult {
    analysed_files(&[(path, code)])
}

pub(super) fn analysed_files(files: &[(&str, &str)]) -> AnalysisResult {
    let parse = |(path, code): &(&str, &str)| {
        let syntax = syn::parse_file(code).unwrap();
        (path.to_string(), code.to_string(), syntax)
    };
    run_analysis(files.iter().map(parse).collect(), &Config::default())
}
