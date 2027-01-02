//! What the analysis knows about the workspace's files before any dimension
//! runs: which are crate roots and what each is built as, and which are
//! compiled in test builds only. Computed once per analysis; every dimension
//! reads this instead of deriving it again.

use std::collections::HashSet;

use super::cfg_prune::AbsentCode;
use super::cfg_test_files::cfg_test_files;
use super::crate_roots::CrateRoots;

#[derive(Debug, Default, Clone)]
pub(crate) struct Workspace {
    pub(crate) roots: CrateRoots,
    pub(crate) cfg_test_files: HashSet<String>,
    /// Where the nodes no build has stood, taken out before any dimension.
    pub(crate) absent: AbsentCode,
}

impl Workspace {
    /// The workspace of `parsed`, its targets by the path rules alone.
    /// Trivial: roots, then the test files.
    // qual:test_helper
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn by_paths(parsed: &[(String, String, syn::File)]) -> Self {
        let roots = CrateRoots::of_parsed(parsed, None);
        let cfg_test_files = cfg_test_files(parsed, &roots);
        Self {
            roots,
            cfg_test_files,
            absent: AbsentCode::default(),
        }
    }

    /// The workspace of `parsed` with `cfg_test_files` as the files of test
    /// builds, its targets by the path rules.
    /// Trivial: roots, then the given set.
    // qual:test_helper
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn with_tests(
        parsed: &[(String, String, syn::File)],
        cfg_test_files: &HashSet<String>,
    ) -> Self {
        Self {
            roots: CrateRoots::of_parsed(parsed, None),
            cfg_test_files: cfg_test_files.clone(),
            absent: AbsentCode::default(),
        }
    }
}
