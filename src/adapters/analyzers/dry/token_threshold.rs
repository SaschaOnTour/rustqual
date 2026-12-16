//! How many tokens a function or fragment needs to take part in duplicate
//! detection, which `[tests].min_tokens` may set differently for test code.

use std::collections::HashSet;

use crate::adapters::shared::cfg_test::{has_cfg_test, has_test_attr};

/// What the duplicate collectors need to know about test code. The default
/// knows of no override, so every function gets `[duplicates].min_tokens`.
#[derive(Debug, Default, Clone, Copy)]
pub struct TestCode<'a> {
    /// `[tests].min_tokens`; `None` inherits `[duplicates].min_tokens`.
    pub min_tokens: Option<usize>,
    /// Whole files classified as test code (the pipeline's `cfg_test_files`).
    pub files: Option<&'a HashSet<String>>,
}

/// The threshold in force at the point a collector has walked to: tracks
/// whether that point is test code, from the file and the enclosing items.
pub(crate) struct TokenThreshold<'a> {
    production: usize,
    test: usize,
    files: Option<&'a HashSet<String>>,
    in_test: bool,
}

impl<'a> TokenThreshold<'a> {
    /// Operation: resolves the unset override, no own calls.
    pub(crate) fn new(production: usize, test_code: &TestCode<'a>) -> Self {
        Self {
            production,
            test: test_code.min_tokens.unwrap_or(production),
            files: test_code.files,
            in_test: false,
        }
    }

    /// Operation: set lookup, no own calls.
    pub(crate) fn enter_file(&mut self, path: &str) {
        self.in_test = self.files.is_some_and(|files| files.contains(path));
    }

    /// Enter an item or function, returning the context to restore on leaving.
    /// Test context is sticky for everything inside.
    /// Operation: attribute checks hidden in a closure.
    pub(crate) fn enter(&mut self, attrs: &[syn::Attribute]) -> bool {
        let is_test = |a: &[syn::Attribute]| has_cfg_test(a) || has_test_attr(a);
        let previous = self.in_test;
        self.in_test = previous || is_test(attrs);
        previous
    }

    pub(crate) fn leave(&mut self, previous: bool) {
        self.in_test = previous;
    }

    /// Operation: one branch, no own calls.
    pub(crate) fn min_tokens(&self) -> usize {
        if self.in_test {
            self.test
        } else {
            self.production
        }
    }
}
