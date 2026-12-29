//! `DeclaredField` — a named field of a struct or of an enum variant, as DRY-007
//! and the marker check see it.

/// Who gets to see the value without the code naming the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ImpliedReader {
    Nobody,
    /// A derived `PartialEq`: whoever compares the type.
    Comparison,
    /// `Serialize`, the text of an error, the layout in memory.
    Always,
}

pub struct DeclaredField {
    pub name: String,
    /// `Shape`, or `Shape::Circle` for a field of a variant.
    pub owner: String,
    pub type_name: String,
    /// Where the type is named: line, and 0-based column in characters.
    pub type_line: usize,
    pub type_column: usize,
    pub file: String,
    pub line: usize,
    /// 0-based column of the name, in characters.
    pub column: usize,
    pub is_test: bool,
    /// An `#[allow(dead_code)]` in force, or an export.
    pub dead_code_exempt: bool,
    pub implied: ImpliedReader,
    /// The name of its type, if it is one without arguments.
    pub of_type: Option<String>,
    /// Whether whoever can name its type can name it.
    pub is_public: bool,
    /// Marked `// qual:api`, or it is public and its type is.
    pub is_api: bool,
    /// Marked `// qual:test_helper`, or its type is.
    pub is_test_helper: bool,
}

impl DeclaredField {
    /// `type` for `r#type`, as a text and an index have it.
    /// Trivial: prefix.
    pub fn plain_name(&self) -> &str {
        self.name.trim_start_matches("r#")
    }

    /// Trivial: one format.
    pub fn qualified_name(&self) -> String {
        format!("{}.{}", self.owner, self.name)
    }
}
