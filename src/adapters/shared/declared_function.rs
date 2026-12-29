//! `DeclaredFunction` — metadata about a declared function, shared across
//! analyzers (DRY dead-code analysis, TQ untested/SUT checks). A plain data
//! type with no analyzer dependency, so it lives in `shared/` rather than
//! inside one analyzer that others reach into.

/// A declared function with metadata for dead-code / test-quality analysis.
#[derive(Default)]
pub struct DeclaredFunction {
    pub name: String,
    pub qualified_name: String,
    pub file: String,
    pub line: usize,
    /// 0-based column of the name: with file and line its identity.
    pub column: usize,
    pub is_test: bool,
    pub is_main: bool,
    pub is_trait_impl: bool,
    /// Declared in an `impl` or a trait: called as a method or through a
    /// type, never by a bare name (see `call_kinds`).
    pub is_method: bool,
    /// Declared `pub`, not merely `pub(crate)`.
    pub is_pub: bool,
    /// Excused from the dead-code question by an attribute: an
    /// `#[allow(dead_code)]` in force at the declaration, or an export
    /// (`#[no_mangle]` and friends), which rustc treats as a live root.
    pub dead_code_exempt: bool,
    /// Whether this function is marked as public API via `// qual:api`.
    pub is_api: bool,
    /// Whether this function is marked as a test-only helper via
    /// `// qual:test_helper`. Narrowly excludes the DRY-002 `testonly`
    /// dead-code finding and TQ-003 (untested) without disabling
    /// other checks.
    pub is_test_helper: bool,
}

impl DeclaredFunction {
    /// Where the name stands: line, and 0-based column in characters.
    /// Trivial: a pair.
    pub fn place(&self) -> (usize, usize) {
        (self.line, self.column)
    }
}
