mod mod_chains;
mod package_roots;
mod target_roots;
mod without_roots;

use crate::adapters::shared::cfg_test_files::collect_cfg_test_file_paths;

// A `(path, code)` workspace and the paths expected present/absent in the
// resulting cfg-test set.
pub(super) type ClassifyCase = (
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static [&'static str],
    &'static [&'static str],
);

/// Run a `(label, workspace, present, absent)` table against the classifier.
/// Shared with the sibling inline-module cases so both describe expectations
/// the same way.
pub(super) fn assert_classification(cases: &[ClassifyCase]) {
    for (label, files, present, absent) in cases {
        let parsed: Vec<(String, String, syn::File)> = files
            .iter()
            .map(|(p, c)| (p.to_string(), c.to_string(), syn::parse_file(c).unwrap()))
            .collect();
        let result = collect_cfg_test_file_paths(&parsed);
        for p in *present {
            assert!(
                result.contains(*p),
                "case {label}: {p} must be cfg-test: {result:?}"
            );
        }
        for a in *absent {
            assert!(
                !result.contains(*a),
                "case {label}: {a} must NOT be cfg-test: {result:?}"
            );
        }
    }
}
