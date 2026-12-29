//! Where a function's name stands.

/// File, line and column of a function's name. Two functions can share a
/// line, never the place of their name, so this is how a finding says which
/// function it is about, from the analysis to every output. Functions a
/// macro writes may share one; they are not told apart.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FunctionPlace {
    pub file: String,
    /// 1-based.
    pub line: usize,
    /// 0-based, counted in characters, as `proc_macro2` counts.
    pub column: usize,
}

impl FunctionPlace {
    /// The place of a name in `file`.
    pub fn new(file: &str, line: usize, column: usize) -> Self {
        Self {
            file: file.to_string(),
            line,
            column,
        }
    }
}
