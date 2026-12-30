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
        // its text, and read again once it is done.
        let written = written(path);
        let text = std::fs::read_to_string(path).map_err(|e| format!("it cannot be read: {e}"));
        Self {
            path: path.to_string(),
            text,
            written,
        }
    }

    /// The report at `path` as it is now: `earlier` where that was read from
    /// `path` and the file has not been written since, else read anew. A
    /// pipe is read once: read again, it is empty.
    /// Operation: a comparison, the read delegated.
    pub fn current(path: &str, earlier: Option<&Arc<Self>>) -> Arc<Self> {
        let unchanged = |file: &&Arc<Self>| {
            file.path == path && file.written.is_some() && file.written == written(path)
        };
        match earlier.filter(unchanged) {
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
