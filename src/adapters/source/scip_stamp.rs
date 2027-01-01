//! A stamp of what a SCIP index was made from, by content.
//!
//! The age of an index says whether its code changed since, as long as both
//! stay where they were written. A cache gives an index back older than a
//! fresh checkout of the same code, so its time says nothing then. The stamp,
//! written beside the index while it is fresh, holds a hash of the index and
//! of each input (`<index>.stamp`); where all of them still match, the index
//! fits whatever the times. Where the index is the one stamped and an input
//! differs, it is outdated whatever the times, too: a copy of it is newer than
//! code it no longer fits. Where there is no stamp, or one of another index,
//! the times decide as before. An input that did not exist is stamped absent,
//! so that writing it later counts as a change.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// What an input that does not exist is stamped with.
const ABSENT: &str = "absent";

/// The first line, so that another file of that name is no stamp.
const HEADER: &str = "rustqual SCIP stamp 1";

/// Where the stamp of the index at `index` is written.
/// Operation: format.
pub(super) fn target(index: &str) -> String {
    format!("{index}.stamp")
}

/// Write `text` to `path` whole or not at all: to a file beside it first,
/// then moved over; `path` as written.
/// Operation: write and rename.
pub(super) fn publish(path: &str, text: &str) -> Result<String, String> {
    let beside = format!("{path}.new");
    let failed = |e: std::io::Error| format!("cannot write {path}: {e}");
    std::fs::write(&beside, text).map_err(failed)?;
    std::fs::rename(&beside, path).map_err(failed)?;
    Ok(path.to_string())
}

/// What the stamp beside an index says about it.
#[derive(Debug, PartialEq)]
pub(super) enum Stamp {
    /// Made of these bytes and of the inputs as they are now.
    Fits,
    /// Made of these bytes, and these inputs differ since, by name.
    Changed(Vec<String>),
    /// No stamp, or one of another index: it says nothing.
    Silent,
    /// A file where the stamp would be that is no stamp.
    Foreign,
}

/// What the stamp beside the index at `index` says, for these bytes and
/// `inputs` as they are now (asked only if there is a stamp).
/// Operation: read and compare, own calls in closures.
pub(super) fn check(
    index: &str,
    bytes: &[u8],
    base: &Path,
    inputs: impl FnOnce() -> Vec<(String, PathBuf)>,
) -> Stamp {
    let path = target(index);
    if !Path::new(&path).exists() {
        return Stamp::Silent;
    }
    let stored = std::fs::read_to_string(&path).unwrap_or_default();
    if stored.lines().next() != Some(HEADER) {
        return Stamp::Foreign;
    }
    let current = text(bytes, &inputs());
    let head = |text: &str| text.lines().take(2).map(str::to_string).collect::<Vec<_>>();
    let entries = |text: &str| -> BTreeMap<String, String> {
        let entry = |line: &str| line.split_once(' ').map(|(h, n)| (n.into(), h.into()));
        text.lines().skip(2).filter_map(entry).collect()
    };
    if stored == current {
        return Stamp::Fits;
    }
    if head(&stored) != head(&current) {
        return Stamp::Silent;
    }
    // An input absent then and now, under a name only one side lists (a
    // new folder's settings), is no change.
    let (then, now) = (entries(&stored), entries(&current));
    let differs = |name: &String, hash: &String, other: &BTreeMap<String, String>| {
        other.get(name).map_or(ABSENT, String::as_str) != hash
    };
    let changed = now.iter().filter(|(name, hash)| differs(name, hash, &then));
    // An input this analysis does not reach (another part of the project)
    // is read where the stamp names it.
    let gone = then.iter().filter(|(name, _)| !now.contains_key(*name));
    let on_disk = |name: &String| file_hash(&base.join(name));
    let gone = gone.filter(|(name, hash)| on_disk(name) != **hash);
    let mut names: Vec<String> = changed.chain(gone).map(|(name, _)| name.clone()).collect();
    names.sort();
    // Only the names differ (another part analysed, another spelling of a
    // file): what is there is what was stamped.
    match names.is_empty() {
        true => Stamp::Fits,
        false => Stamp::Changed(names),
    }
}

/// The names the stamp beside the index at `index` lists, if there is one.
/// Operation: read and split.
pub(super) fn stamped_names(index: &str) -> Vec<String> {
    let stored = std::fs::read_to_string(target(index)).unwrap_or_default();
    let name = |line: &str| line.split_once(' ').map(|(_, name)| name.to_string());
    match stored.lines().next() == Some(HEADER) {
        true => stored.lines().skip(2).filter_map(name).collect(),
        false => Vec::new(),
    }
}

/// The text of a stamp: the header, the hash of the index, then one line for
/// each input in the order given.
/// Operation: one line per input, own call in the closure.
pub(super) fn text(bytes: &[u8], inputs: &[(String, PathBuf)]) -> String {
    let mut text = format!("{HEADER}\nindex {}\n", content_hash(bytes));
    for (name, file) in inputs {
        let hash = file_hash(file);
        text.push_str(&format!("{hash} {name}\n"));
    }
    text
}

/// The hash of a file's contents, or `ABSENT`.
/// Operation: read and hash.
fn file_hash(file: &Path) -> String {
    let hashed = std::fs::read(file).ok().map(|bytes| content_hash(&bytes));
    hashed.unwrap_or_else(|| ABSENT.to_string())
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
