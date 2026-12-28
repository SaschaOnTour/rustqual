//! Per-file state record: the production lines a file has and the length it
//! may have.

/// The length of one analysed file. Every file has one, also below its limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRecord {
    pub file: String,
    /// Code lines outside `#[cfg(test)]` items, as `file_length` counts them.
    pub production_lines: usize,
    /// The `file_length` the file is measured against: `[srp]` or `[tests]`.
    pub length_limit: usize,
    /// At `[srp].nearly_full` of its limit or more, but not over it: a note
    /// that new code belongs in a file of its own, not a finding.
    pub nearly_full: bool,
}
