//! A stamp of what a SCIP index was made from, by content.
//!
//! The age of an index says whether its code changed since, as long as both
//! stay where they were written. A cache gives an index back older than a
//! fresh checkout of the same code, so its time says nothing then. The stamp,
//! written beside the index while it is fresh, holds a hash of the index and
//! of each file of its project (`<index>.stamp`); where all of them still
//! match, the index fits whatever the times. Where the index is the one
//! stamped and a file differs, is new or is gone, it is outdated whatever the
//! times, too: a copy of it is newer than code it no longer fits. Where there
//! is no stamp, or one of another index, the times decide as before.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The first line, so that another file of that name is no stamp; the
/// number is the version of the format.
const HEADER: &str = "rustqual SCIP stamp 2";

/// How the first line of every version begins: a stamp of another version
/// says nothing, and is written over.
const ANY_VERSION: &str = "rustqual SCIP stamp ";

/// Where the stamp of the index at `index` is written.
/// Operation: format.
pub(super) fn target(index: &str) -> String {
    format!("{index}.stamp")
}

/// Write each `(path, text)` whole, or none of them: each to a file of its
/// own beside its path first, one that did not exist, then all moved over.
/// A move that fails after others succeeded (a disk gone meanwhile) says
/// which stamps were written. The paths as written.
/// Operation: write all, then move all, own calls in closures.
pub(super) fn publish(stamps: &[(String, String)]) -> Result<Vec<String>, String> {
    let mut written: Vec<(PathBuf, &str)> = Vec::new();
    for (path, text) in stamps {
        match beside(path, text) {
            Ok(file) => written.push((file, path)),
            Err(e) => {
                written
                    .iter()
                    .for_each(|(file, _)| drop(std::fs::remove_file(file)));
                return Err(e);
            }
        }
    }
    let mut done = Vec::new();
    for (at, (file, path)) in written.iter().enumerate() {
        if let Err(e) = std::fs::rename(file, path) {
            written[at..]
                .iter()
                .for_each(|(file, _)| drop(std::fs::remove_file(file)));
            let before = match done.is_empty() {
                true => String::new(),
                false => format!("; written before: {}", done.join(", ")),
            };
            return Err(format!("cannot write {path}: {e}{before}"));
        }
        done.push(path.to_string());
    }
    Ok(done)
}

/// `text` in a new file beside `path`, under a name no file had.
/// Operation: create exclusively, then write.
fn beside(path: &str, text: &str) -> Result<PathBuf, String> {
    let failed = |e: std::io::Error| format!("cannot write {path}: {e}");
    let mut number = 0u32;
    let (file, mut handle) = loop {
        let file = PathBuf::from(format!("{path}.{}.{number}.tmp", std::process::id()));
        match std::fs::File::options()
            .write(true)
            .create_new(true)
            .open(&file)
        {
            Ok(handle) => break (file, handle),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => number += 1,
            Err(e) => return Err(failed(e)),
        }
    };
    let wrote = handle
        .write_all(text.as_bytes())
        .and_then(|()| handle.sync_all());
    wrote.map_err(|e| {
        drop(std::fs::remove_file(&file));
        failed(e)
    })?;
    Ok(file)
}

/// What the stamp beside an index says about it.
#[derive(Debug, PartialEq)]
pub(super) enum Stamp {
    /// Made of these bytes and of the files as they are now.
    Fits,
    /// Made of these bytes, and these files differ since, by name.
    Changed(Vec<String>),
    /// No stamp, one of another index or of another version: it says
    /// nothing.
    Silent,
    /// Something where the stamp would be that is no stamp: no plain file
    /// (a link, a pipe, a folder) or one that is not in a stamp's form.
    Foreign,
}

/// What the stamp beside the index at `index` says, for these bytes and the
/// `files` of its project as they are now (asked only if there is a stamp).
/// Operation: read and compare, own calls in closures.
pub(super) fn check(
    index: &str,
    bytes: &[u8],
    files: impl FnOnce() -> Vec<(String, PathBuf)>,
) -> Stamp {
    let stored = match read(&target(index)) {
        Read::Nothing => return Stamp::Silent,
        Read::Other => return Stamp::Foreign,
        Read::Text(text) => text,
    };
    let Some((hash, then)) = parsed(&stored) else {
        return match stored.starts_with(ANY_VERSION) && !stored.starts_with(HEADER) {
            true => Stamp::Silent,
            false => Stamp::Foreign,
        };
    };
    if hash != content_hash(bytes) {
        return Stamp::Silent;
    }
    let now: BTreeMap<String, String> = files()
        .into_iter()
        .filter_map(|(name, file)| Some((name, file_hash(&file)?)))
        .collect();
    let differs = |name: &&String| then.get(*name) != now.get(*name);
    let names = then.keys().chain(now.keys()).filter(differs);
    let mut names: Vec<String> = names.cloned().collect();
    names.sort();
    names.dedup();
    match names.is_empty() {
        true => Stamp::Fits,
        false => Stamp::Changed(names),
    }
}

/// What stands at a path where a stamp would be.
enum Read {
    Nothing,
    /// Not a plain file, or one that cannot be read as text.
    Other,
    Text(String),
}

/// Read the file at `path` only if it is a plain file: a pipe would block,
/// and a link is not the stamp's to follow.
/// Operation: metadata, then read.
fn read(path: &str) -> Read {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Read::Nothing,
        Ok(meta) if meta.file_type().is_file() => {
            std::fs::read_to_string(path).map_or(Read::Other, Read::Text)
        }
        _ => Read::Other,
    }
}

/// The index hash and the files of a stamp of this version, or `None` if
/// the text is not one in every line.
/// Operation: line by line, no own calls.
fn parsed(text: &str) -> Option<(String, BTreeMap<String, String>)> {
    let mut lines = text.lines();
    (lines.next()? == HEADER).then_some(())?;
    let hash = lines.next()?.strip_prefix("index ")?;
    is_hash(hash).then_some(())?;
    let mut files = BTreeMap::new();
    for line in lines {
        let (hash, name) = line.split_once(' ')?;
        (is_hash(hash) && !name.is_empty()).then_some(())?;
        files.insert(name.to_string(), hash.to_string());
    }
    Some((hash.to_string(), files))
}

/// How many hex digits a 64-bit hash has.
const HEX_DIGITS: usize = 16;

/// Whether `text` is a hash as `content_hash` writes it.
/// Operation: two checks.
fn is_hash(text: &str) -> bool {
    let Some((hash, length)) = text.split_once('-') else {
        return false;
    };
    let hex = hash.len() == HEX_DIGITS && hash.bytes().all(|b| b.is_ascii_hexdigit());
    hex && !length.is_empty() && length.bytes().all(|b| b.is_ascii_digit())
}

/// The text of a stamp: the header, the hash of the index, then one line for
/// each file in the order given.
/// Operation: one line per file, own call in the closure.
pub(super) fn text(bytes: &[u8], files: &[(String, PathBuf)]) -> String {
    let mut text = format!("{HEADER}\nindex {}\n", content_hash(bytes));
    let hashed = files
        .iter()
        .filter_map(|(name, file)| Some((name, file_hash(file)?)));
    for (name, hash) in hashed {
        text.push_str(&format!("{hash} {name}\n"));
    }
    text
}

/// The hash of a file's contents, if it can be read: one that cannot is
/// left out, in the stamp and when it is checked alike.
/// Operation: read and hash.
fn file_hash(file: &Path) -> Option<String> {
    std::fs::read(file).ok().map(|bytes| content_hash(&bytes))
}

/// Where 64-bit FNV-1a starts, and what it multiplies by.
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// A hash of `bytes` that stays the same from one run, build and version to
/// the next (64-bit FNV-1a), with their length. It is to notice a change, not
/// to withstand an attack.
/// Operation: one pass over the bytes.
fn content_hash(bytes: &[u8]) -> String {
    let mut hash = FNV_OFFSET;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    format!("{hash:016x}-{}", bytes.len())
}
