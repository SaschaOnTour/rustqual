//! A coverage report, read once per analysis: the checks, the summary and a
//! report that arrives through a pipe all see the same text.

use std::time::SystemTime;

/// A coverage report as read: its text, or why it cannot be read, whether
/// its bytes were no UTF-8 (no text then), and when it was written (`None`
/// where the file system does not say).
#[derive(Debug, Clone)]
pub struct CoverageFile {
    pub path: String,
    pub text: Result<String, String>,
    pub no_utf8: bool,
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
        let bytes = std::fs::read(path).map_err(|e| format!("it cannot be read: {e}"));
        // Bytes that are no UTF-8 are no report at all, which the format
        // check says (an LCOV file in Latin-1, a UTF-16 export), never
        // repaired: a repaired path may name another file. A NUL byte is
        // valid UTF-8 but never JSON text: UTF-16 without a byte order mark.
        let decoded = bytes.map(String::from_utf8);
        let nul = |text: &String| text.contains('\0');
        let no_utf8 = matches!(&decoded, Ok(Err(_)))
            || decoded.as_ref().is_ok_and(|d| d.as_ref().is_ok_and(nul));
        let text = decoded.map(Result::unwrap_or_default);
        Self {
            path: path.to_string(),
            text,
            no_utf8,
            written,
        }
    }

    /// The report at `path` for watch mode, which reads it again on every
    /// run: a file (or a directory, which says why not), never a stream,
    /// which gives its text once and blocks a run until something writes
    /// to it; that is not opened and gives why instead.
    /// Operation: a mode test, the read delegated.
    pub fn read_in_watch(path: &str) -> Self {
        if !is_stream(path) {
            return Self::read(path);
        }
        Self {
            path: path.to_string(),
            text: Err(STREAM_IN_WATCH.to_string()),
            no_utf8: false,
            written: None,
        }
    }
}

/// Why watch mode reads no stream.
const STREAM_IN_WATCH: &str = "it is a pipe or a device, which watch mode would \
    read only once, as it reads the report again on every run: write the report to a file";

/// Whether `path` is a stream: something that is neither a file nor a
/// directory (a pipe, `/dev/stdin`, a device).
/// Operation: a metadata read.
fn is_stream(path: &str) -> bool {
    std::fs::metadata(path).is_ok_and(|m| !m.is_file() && !m.is_dir())
}

/// When the file at `path` was last written, where the file system says.
/// Operation: a metadata read.
fn written(path: &str) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}
