//! A stamp of what a SCIP index was made from, by content.
//!
//! The age of an index says whether its code changed since, as long as both
//! stay where they were written. A cache gives an index back older than a
//! fresh checkout of the same code, so its time says nothing then. The stamp,
//! written beside the index while it is fresh (`<index>.stamp`), holds a hash
//! of the index, where its project lies from there, and a hash of each
//! document the index lists and of each setting cargo reads to build it.
//! Where all of them still match, the index fits whatever the times; where
//! one differs, is new or is gone, it is outdated whatever the times. A stamp
//! is JSON of exactly this form and version; anything else at its place is
//! no stamp, is never written over, and keeps the index from use, as the
//! times cannot be trusted where someone meant to stamp it.

use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

/// What the `format` of a stamp says, so that another JSON file of that
/// name is no stamp.
const FORMAT: &str = "rustqual SCIP stamp";

/// The version of the form; a stamp of another one is no stamp of this.
const VERSION: u32 = 3;

/// How a stamp of an earlier version began, to name it as one.
const EARLIER: &str = "rustqual SCIP stamp ";

/// A stamp as written.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StampFile {
    format: String,
    version: u32,
    /// The hash of the index.
    pub(super) index: String,
    /// The folder of the index's project, from the folder of the index.
    pub(super) base: String,
    /// The hash of each document of the index, by its name in the index.
    pub(super) documents: Hashes,
    /// The hash of each setting, by its path from the base.
    pub(super) settings: Hashes,
}

/// Hashes by name; read, a name may stand once only.
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
#[serde(transparent)]
pub(super) struct Hashes(pub(super) BTreeMap<String, String>);

impl<'de> Deserialize<'de> for Hashes {
    /// Integration: the map read by its visitor.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(UniqueNames)
    }
}

/// Reads a map of hashes and refuses a name given twice or a value that is
/// no hash.
struct UniqueNames;

impl<'de> Visitor<'de> for UniqueNames {
    type Value = Hashes;

    /// Trivial: the expectation.
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("hashes by name")
    }

    /// Operation: one entry after the other.
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Hashes, A::Error> {
        use serde::de::Error;
        let mut hashes = BTreeMap::new();
        while let Some((name, hash)) = map.next_entry::<String, String>()? {
            if !is_hash(&hash) {
                return Err(A::Error::custom(format!("{hash} is no hash")));
            }
            if hashes.insert(name.clone(), hash).is_some() {
                return Err(A::Error::custom(format!("{name} stands twice")));
            }
        }
        Ok(Hashes(hashes))
    }
}

impl StampFile {
    /// The stamp of an index of these bytes, its project at `base` from the
    /// index's folder, with these hashes.
    /// Operation: construction.
    pub(super) fn new(bytes: &[u8], base: String, documents: Hashes, settings: Hashes) -> Self {
        Self {
            format: FORMAT.to_string(),
            version: VERSION,
            index: content_hash(bytes),
            base,
            documents,
            settings,
        }
    }
}

/// The text of `stamp`.
/// Operation: serialise.
pub(super) fn text(stamp: &StampFile) -> String {
    let text = serde_json::to_string_pretty(stamp).unwrap_or_default();
    format!("{text}\n")
}

/// Whether `stamp` is a stamp of the index of these bytes.
/// Integration: one comparison.
pub(super) fn is_stamp_of(stamp: &StampFile, bytes: &[u8]) -> bool {
    stamp.index == content_hash(bytes)
}

/// The names whose hash differs between `stamp` and the hashes now, where a
/// name on one side only differs as well.
/// Operation: both sides walked, no own calls.
pub(super) fn changed(stamp: &StampFile, documents: &Hashes, settings: &Hashes) -> Vec<String> {
    let mut names = Vec::new();
    for (then, now) in [(&stamp.documents, documents), (&stamp.settings, settings)] {
        let differs = |name: &&String| then.0.get(*name) != now.0.get(*name);
        let all = then.0.keys().chain(now.0.keys()).filter(differs);
        names.extend(all.cloned());
    }
    names.sort();
    names.dedup();
    names
}

/// What stands where the stamp of an index would be.
pub(super) enum Found {
    Nothing,
    /// Something that is no stamp of this version, and why.
    Foreign(String),
    Stamp(StampFile),
}

/// What stands at the stamp's place of the index at `index`: read only if
/// it is a plain file (a pipe would block, a link is not the stamp's to
/// follow), taken only if it is a stamp of this form and version in every
/// part.
/// Operation: metadata, read, parse.
pub(super) fn found(index: &str) -> Found {
    let path = target(index);
    let text = match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Found::Nothing,
        Ok(meta) if meta.file_type().is_file() => std::fs::read_to_string(&path),
        _ => return Found::Foreign(format!("{path} is no plain file")),
    };
    let Ok(text) = text else {
        return Found::Foreign(format!("{path} cannot be read as text"));
    };
    let parsed = serde_json::from_str::<StampFile>(&text);
    match parsed {
        Ok(stamp)
            if stamp.format == FORMAT && stamp.version == VERSION && is_hash(&stamp.index) =>
        {
            Found::Stamp(stamp)
        }
        _ if text.starts_with(EARLIER) => Found::Foreign(format!(
            "{path} is a stamp of an earlier version of rustqual"
        )),
        _ => Found::Foreign(format!("{path} is no stamp of this version of rustqual")),
    }
}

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

/// The hash of the file at `path`, read through links: `None` where there
/// is none; an error where something stands there that is no regular file
/// (a pipe would block) or cannot be read.
/// Operation: metadata, read, hash.
pub(super) fn file_hash(path: &Path) -> Result<Option<String>, String> {
    let meta = match std::fs::metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", path.display())),
        Ok(meta) => meta,
    };
    if !meta.is_file() {
        return Err(format!("{} is no regular file", path.display()));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Some(content_hash(&bytes)))
}

/// Where 64-bit FNV-1a starts, and what it multiplies by.
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// A hash of `bytes` that stays the same from one run, build and version to
/// the next (64-bit FNV-1a), with their length. It is to notice a change, not
/// to withstand an attack.
/// Operation: one pass over the bytes.
pub(super) fn content_hash(bytes: &[u8]) -> String {
    let mut hash = FNV_OFFSET;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    format!("{hash:016x}-{}", bytes.len())
}
