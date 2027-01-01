//! DRY-007: fields production never reads.

mod exemptions;
mod index;
mod reads;

use crate::adapters::analyzers::dry::dead_types::detect_dead_types;
use crate::adapters::analyzers::dry::unread_fields::{detect_unread_fields, UnreadFieldKind};
use crate::adapters::analyzers::dry::usage::Usage;
use crate::adapters::shared::cfg_test_files::collect_cfg_test_file_paths;
use crate::adapters::source::markers::{collect_api_lines, collect_test_helper_lines};
use crate::adapters::source::scip::ScipIndex;

type Parsed = Vec<(String, String, syn::File)>;

/// What is reported, as `unread S.x` and `tests S.x`, and the advice.
fn reported_with(parsed: &Parsed, index: Option<&ScipIndex>) -> Vec<(String, String)> {
    let api = collect_api_lines(parsed);
    let helpers = collect_test_helper_lines(parsed);
    let tests = collect_cfg_test_file_paths(parsed);
    let workspace = crate::adapters::shared::workspace::Workspace::with_tests(parsed, &tests);

    let usage = Usage::of(parsed, &api, &helpers, &workspace).with_index(index);
    let dead = detect_dead_types(&usage);
    let found = detect_unread_fields(&usage, &dead).into_iter();
    let shown = found.map(|w| {
        let kind = match w.kind {
            UnreadFieldKind::Unread => "unread",
            UnreadFieldKind::TestOnly => "tests",
        };
        (format!("{kind} {}", w.name), w.suggestion)
    });
    shown.collect()
}

/// What is reported in `code` without an index.
fn reported(code: &str) -> Vec<String> {
    let file = syn::parse_file(code).unwrap_or_else(|e| panic!("{e}\n{code}"));
    let parsed = vec![("src/lib.rs".to_string(), code.to_string(), file)];
    let found = reported_with(&parsed, None).into_iter();
    found.map(|(what, _)| what).collect()
}
