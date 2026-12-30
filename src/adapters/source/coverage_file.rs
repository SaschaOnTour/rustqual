//! A coverage report, read once per analysis: the checks, the summary and a
//! report that arrives through a pipe all see the same text.

use std::sync::Arc;
use std::time::SystemTime;

/// A coverage report as read: its text, or why it cannot be read, and when
/// it was written (`None` where the file system does not say).
#[derive(Debug, Clone)]
pub struct CoverageFile {
    pub path: String,
    pub text: Result<String, String>,
    pub written: Option<SystemTime>,
}

impl CoverageFile {
    /// The report at `path`, read now.
    /// Operation: file reads.
    pub fn read(path: &str) -> Self {
        // The time first: a report still being written is then older than
        // its text, so a source written meanwhile counts as written after
        // it and is left out, never the other way round.
        let written = written(path);
        // Bytes that are no UTF-8 are text to the format check all the
        // same: an LCOV file in Latin-1 or UTF-16 is no JSON export, not a
        // report that cannot be read.
        let text = std::fs::read(path)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .map_err(|e| format!("it cannot be read: {e}"));
        Self {
            path: path.to_string(),
            text,
            written,
        }
    }

    /// The report at `path` as it is now: a file read anew, since one
    /// replaced by another of the same time is new, and a path where nothing
    /// is any more, which says so; `earlier` where that was read from `path`
    /// and something is there that is no file, as a pipe read twice is
    /// empty.
    /// Operation: a comparison, the read delegated.
    pub fn current(path: &str, earlier: Option<&Arc<Self>>) -> Arc<Self> {
        let no_file = std::fs::metadata(path).is_ok_and(|m| !m.is_file());
        let kept = |file: &&Arc<Self>| file.path == path && no_file;
        match earlier.filter(kept) {
            Some(file) => Arc::clone(file),
            None => Arc::new(Self::read(path)),
        }
    }
}

/// When the file at `path` was last written, where the file system says.
/// Operation: a metadata read.
fn written(path: &str) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}
