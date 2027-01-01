//! `DeclaredFunction` — metadata about a declared function, shared across
//! analyzers (DRY dead-code analysis, TQ untested/SUT checks). A plain data
//! type with no analyzer dependency, so it lives in `shared/` rather than
//! inside one analyzer that others reach into.

/// How a call can run a function: a free function by a bare or module path
/// (`q()`, `m::q()`), a method with a receiver also by a method call
/// (`x.q()`), an associated function without one only through its type
/// (`B::q()`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CallForm {
    #[default]
    Free,
    Method,
    Associated,
}

impl CallForm {
    /// The form of an item of an `impl` or a trait with this signature.
    /// Trivial: one branch.
    pub fn of_item(sig: &syn::Signature) -> Self {
        match sig.receiver() {
            Some(_) => CallForm::Method,
            None => CallForm::Associated,
        }
    }
}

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
    /// A test entry point (`#[test]` and the other test attributes), or a
    /// function an attribute macro rustqual does not know may call (an alias
    /// of `#[test]`, a template that writes tests), on it or on the module,
    /// `impl` or trait around it: in test code a root, which nothing in the
    /// code calls.
    pub is_test_entry: bool,
    /// A test in some build (`#[test]`, also `#[cfg_attr(test, test)]`): the
    /// test harness runs it, whatever else calls it.
    pub runs_as_test: bool,
    pub is_main: bool,
    pub is_trait_impl: bool,
    /// How a call can mean it: by a bare or module path, as a method, or
    /// only through its type (see `call_kinds`).
    pub call_form: CallForm,
    /// Declared `pub`, not merely `pub(crate)`.
    pub is_pub: bool,
    /// Excused from the dead-code question by an attribute: an
    /// `#[allow(dead_code)]` in force at the declaration, or an export
    /// (`#[no_mangle]` and friends), which rustc treats as a live root.
    pub dead_code_exempt: bool,
    /// Whether this function is marked as public API via `// qual:api`.
    pub is_api: bool,
    /// For a function a block declares (`fn run() { fn leaf() {} }`): the
    /// key a call that sees it records instead of its name (`scoped_key`),
    /// so a namesake in another body is another function.
    pub scope_key: Option<String>,
    /// Whether this function is marked as a test-only helper via
    /// `// qual:test_helper`. Narrowly excludes the DRY-002 `testonly`
    /// dead-code finding and TQ-003 (untested) without disabling
    /// other checks.
    pub is_test_helper: bool,
}

/// The key of the function `name` a block declares at `at` in `file`.
/// Trivial: one format.
pub fn scoped_key(name: &str, file: &str, (line, column): (usize, usize)) -> String {
    format!("{name}@{file}:{line}:{column}")
}

/// The name a key of `scoped_key` was made of (`leaf` of `leaf@…`, `leaf()`
/// of `leaf@…()`), any other key as it is.
/// Operation: one split.
pub fn unscoped(key: &str) -> String {
    match key.split_once('@') {
        Some((name, rest)) => format!("{name}{}", if rest.ends_with("()") { "()" } else { "" }),
        None => key.to_string(),
    }
}

impl DeclaredFunction {
    /// Where the name stands: line, and 0-based column in characters.
    /// Trivial: a pair.
    pub fn place(&self) -> (usize, usize) {
        (self.line, self.column)
    }
}
