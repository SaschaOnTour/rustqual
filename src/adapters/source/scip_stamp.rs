//! A stamp of what a SCIP index was made from, by content.
//!
//! The age of an index says whether its code changed since, as long as both
//! stay where they were written. A cache gives an index back older than a
//! fresh checkout of the same code, so its time says nothing then. The stamp,
//! written beside the index while it is fresh, holds a hash of the index and
//! of each input (`<index>.stamp`); where all of them still match, the index
//! fits whatever the times. Where one does not, or there is no stamp, the
//! times decide as before. An input that did not exist is stamped absent, so
//! that writing it later counts as a change.

use std::path::{Path, PathBuf};

/// The first line, so that another file of that name is no stamp.
const HEADER: &str = "rustqual SCIP stamp 1";

/// Write the stamp of the index at `index` with these bytes and `inputs`, by
/// name; the path of the stamp.
/// Operation: format and write.
pub(super) fn write(
    index: &str,
    bytes: &[u8],
    inputs: &[(String, PathBuf)],
) -> Result<String, String> {
    let path = format!("{index}.stamp");
    let text = stamp_of(bytes, inputs);
    std::fs::write(&path, text).map_err(|e| format!("cannot write {path}: {e}"))?;
    Ok(path)
}

/// Whether the stamp beside the index at `index` was made of these bytes and
/// of `inputs` as they are now.
/// Operation: read and compare.
pub(super) fn holds(index: &str, bytes: &[u8], inputs: &[(String, PathBuf)]) -> bool {
    let stamp = std::fs::read_to_string(format!("{index}.stamp"));
    stamp.is_ok_and(|stamp| stamp == stamp_of(bytes, inputs))
}

/// The text of a stamp: the header, the hash of the index, then one line for
/// each input in the order given.
/// Operation: one line per input, own call in the closure.
fn stamp_of(bytes: &[u8], inputs: &[(String, PathBuf)]) -> String {
    let hash_of = |file: &Path| std::fs::read(file).ok().map(|bytes| content_hash(&bytes));
    let mut text = format!("{HEADER}\nindex {}\n", content_hash(bytes));
    for (name, file) in inputs {
        let hash = hash_of(file).unwrap_or_else(|| "absent".to_string());
        text.push_str(&format!("{hash} {name}\n"));
    }
    text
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
