//! Whether a SCIP index is older than the code it was made from: by its
//! stamp where one stands beside it, whatever the times; by the times where
//! none does. And writing that stamp.

use super::scip::Reader;
use super::scip_covered::{
    covered, hashes, lexical, outside_the_index, relative_name, resolved, Covered,
};
use super::scip_dates;
use super::scip_stamp::{self, Found, Hashes, StampFile};
use super::scip_workspace::made_for_a_part;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Write a stamp beside each index at `paths`: what it was made from, by
/// content, so a copy of it restored later is fresh as long as that has not
/// changed, whatever the times. Refused for an index its stamp calls
/// outdated, one older than its code, one that knows none of the analysed
/// files, one made for a part of a workspace, one that lists a document that
/// is gone, one whose workspace cargo cannot describe or whose inputs cannot
/// all be read, and where a stamp would overwrite an index or something that
/// is no stamp of this version: then none is written.
/// The paths of the stamps written.
/// Operation: prepare all, then publish, own calls in closures.
pub(crate) fn stamp(
    paths: &[String],
    root: &Path,
    analysed: &[PathBuf],
) -> Result<Vec<String>, String> {
    let prepare = |path: &String| prepared(path, paths, root, analysed);
    let stamps = paths.iter().map(prepare).collect::<Result<Vec<_>, _>>()?;
    scip_stamp::publish(&stamps)
}

/// The stamp of the index at `path` and where it goes, by the same
/// judgement reading it gives: its stamp first, its time where none is there
/// or one of another index.
/// Operation: read, check, own calls in closures.
fn prepared(
    path: &String,
    paths: &[String],
    root: &Path,
    analysed: &[PathBuf],
) -> Result<(String, String), String> {
    let read = read_one(&mut Reader::default(), path, root)?;
    let full = |file: &PathBuf| file.canonicalize().unwrap_or_else(|_| file.clone());
    let known: HashSet<PathBuf> = read.files.iter().map(full).collect();
    if !analysed.iter().any(|file| known.contains(&full(file))) {
        return Err(format!(
            "the SCIP index {path} knows none of the analysed files: it was made from other code"
        ));
    }
    if let Some(why) = made_for_a_part(path, &read) {
        return Err(why);
    }
    let target = scip_stamp::target(path);
    if paths.contains(&target) {
        return Err(format!(
            "{target} is one of the indexes given; it is not overwritten"
        ));
    }
    let trusted = trust(path, &read.bytes, || current(&read));
    let now = || current(&read).map_err(|e| format!("cannot stamp {path}: {e}"));
    let now = match trusted {
        Trust::Fits => now()?,
        // An index written again may come out byte for byte the same (a
        // comment reworded); nothing tells it from a copy of the old one, so
        // only the one who wrote it can drop the stamp.
        Trust::Changed(names) => {
            let names = shown_again(&read.base, root, names).join(", ");
            return Err(format!(
                "the SCIP index {path} is older than {names}, as its stamp says; write it again first, and if it comes out the same, delete {target}"
            ));
        }
        Trust::Refused(why) => return Err(why),
        // What is stamped now must be what the index was made of: no file it
        // covers, and none analysed, may be newer.
        Trust::Unstamped | Trust::OtherIndex => {
            let now = now()?;
            let gone = gone_documents(&read);
            if !gone.is_empty() {
                return Err(format!(
                    "the SCIP index {path} lists {}, which is not there any more; write it again first",
                    gone.join(", ")
                ));
            }
            let covered = now.covered.paths();
            let newer = scip_dates::newer_than_stamped(path, root, analysed, &read, &covered);
            if !newer.is_empty() {
                return Err(format!(
                    "the SCIP index {path} is older than {}; write it again first",
                    newer.join(", ")
                ));
            }
            now
        }
    };
    let base = relative_name(&resolved(&read.base), &index_folder(path))
        .map_err(|e| format!("cannot stamp {path}: {e}"))?;
    let stamp = StampFile::new(&read.bytes, base, now.documents, now.settings);
    Ok((target, scip_stamp::text(&stamp)))
}

/// An index as read: its bytes, the files it knows that exist, the names of
/// all its documents, and the folder its names are relative to (its
/// project, else the root).
pub(super) struct ReadIndex {
    pub(super) bytes: Vec<u8>,
    pub(super) files: Vec<PathBuf>,
    pub(super) documents: Vec<String>,
    pub(super) base: PathBuf,
}

/// Read the index at `path` into `reader`, its project where its stamp
/// places it, if a stamp of it stands beside it.
/// Operation: read and decode, errors named.
pub(super) fn read_one(reader: &mut Reader, path: &str, root: &Path) -> Result<ReadIndex, String> {
    let named = |e: String| format!("cannot use the SCIP index {path}: {e}");
    let bytes = std::fs::read(path).map_err(|e| named(e.to_string()))?;
    reader.stamped_base = match scip_stamp::found(path) {
        Found::Stamp(stamp) if scip_stamp::is_stamp_of(&stamp, &bytes) => {
            Some(index_folder(path).join(&stamp.base))
        }
        _ => None,
    };
    let files = reader.read(&bytes, root).map_err(named)?;
    let base = reader.project.clone().unwrap_or_else(|| root.to_path_buf());
    let documents = std::mem::take(&mut reader.documents);
    Ok(ReadIndex {
        bytes,
        files,
        documents,
        base,
    })
}

/// What changed since the index at `path` was written, by the names the
/// analysis gives the files: by content where its stamp speaks for it; by
/// time where there is none, and a document it lists that is gone. An error,
/// the reason, for an index made for a part of a workspace, and where
/// something stands at the stamp's place that cannot vouch for it: the times
/// cannot be trusted there either.
/// Operation: the stamp, then the time check, own calls in closures.
pub(super) fn newer_inputs(
    path: &str,
    root: &Path,
    analysed: &[PathBuf],
    read: &ReadIndex,
    built_from: Option<&[PathBuf]>,
) -> Result<Vec<String>, String> {
    if let Some(why) = made_for_a_part(path, read) {
        return Err(why);
    }
    match trust(path, &read.bytes, || current(read)) {
        Trust::Fits => Ok(Vec::new()),
        Trust::Changed(names) => Ok(shown_again(&read.base, root, names)),
        Trust::Unstamped => {
            // What cargo names for the index's workspace: nothing of it
            // may lie outside the indexed folder, which no index lists.
            let of_index = built_from.and_then(|files| of_the_index(&read.base, files));
            of_index
                .as_deref()
                .map_or(Ok(()), |files| code_inside(&read.base, files))?;
            let mut newer =
                scip_dates::newer_inputs(path, root, analysed, read, of_index.as_deref());
            newer.extend(shown_again(&read.base, root, gone_documents(read)));
            newer.sort();
            newer.dedup();
            Ok(newer)
        }
        Trust::OtherIndex => Err(format!(
            "{} is the stamp of another index; stamp this one with `--stamp-index`, or delete it",
            scip_stamp::target(path)
        )),
        Trust::Refused(why) => Err(why),
    }
}

/// What cargo builds the workspace of the index at `base` from (its
/// manifest first, then each package's manifest and target roots): the
/// analysis's `built_from` where cargo answered for that workspace, else
/// cargo's answer there (a nested workspace indexed on its own, in a run
/// over the package around it); none where cargo cannot answer there, and
/// the path rules judge its dates.
/// Operation: comparison, cargo's answer in a closure.
fn of_the_index(base: &Path, built_from: &[PathBuf]) -> Option<Vec<PathBuf>> {
    let asked = || {
        let inputs = super::cargo_metadata::build_inputs(base).ok()?;
        let packages = inputs.packages.into_iter();
        let files = packages.flat_map(|p| std::iter::once(p.manifest).chain(p.target_roots));
        let manifest = inputs.workspace_root.join("Cargo.toml");
        Some(std::iter::once(manifest).chain(files).collect())
    };
    match is_for(built_from, base) {
        true => Some(built_from.to_vec()),
        false => asked(),
    }
}

/// Whether the code of the workspace of the index at `base`, as cargo
/// builds it from `files` (manifests, each by its folder, and target roots),
/// lies inside `base`.
/// Operation: the check, a closure.
fn code_inside(base: &Path, files: &[PathBuf]) -> Result<(), String> {
    let folder = |path: &PathBuf| match path.file_name().is_some_and(|n| n == "Cargo.toml") {
        true => path
            .parent()
            .map_or_else(|| path.clone(), Path::to_path_buf),
        false => path.clone(),
    };
    outside_the_index(base, files.iter().map(folder))
}

/// Whether cargo's `built_from`, the workspace's manifest first, is of the
/// workspace of the project at `base`.
/// Operation: comparison of canonical folders.
fn is_for(built_from: &[PathBuf], base: &Path) -> bool {
    let canonical = |path: &Path| path.canonicalize().ok();
    let answered = built_from
        .first()
        .and_then(|m| m.parent())
        .and_then(canonical);
    answered.is_some() && answered == canonical(&super::scip_workspace::workspace_of(base))
}

/// The documents the index `read` lists that are not there any more, by
/// their names there; not those in cargo's default target directory of its
/// project, whose generated files a `cargo clean` removes.
/// Operation: filter.
fn gone_documents(read: &ReadIndex) -> Vec<String> {
    let target = read.base.join("target");
    let generated = |path: &Path| path.starts_with(&target);
    let path = |name: &String| read.base.join(name);
    let gone = read.documents.iter().map(|name| (name, path(name)));
    let gone = gone.filter(|(_, path)| !generated(path) && std::fs::metadata(path).is_err());
    gone.map(|(name, _)| name.clone()).collect()
}

/// What the stamp beside an index says about it.
enum Trust {
    /// Made of these bytes and of the files as they are now.
    Fits,
    /// Made of these bytes, and these files differ since, by the stamp's
    /// names.
    Changed(Vec<String>),
    /// There is none.
    Unstamped,
    /// A stamp of another index.
    OtherIndex,
    /// Something that cannot vouch for the index, and why: no stamp of this
    /// version, or one whose files cannot be read now.
    Refused(String),
}

/// What the stamp beside the index at `path` says, for these bytes and the
/// files it covers as they are `now` (asked only if it is a stamp of them).
/// Operation: read and compare, own calls in closures.
fn trust(path: &str, bytes: &[u8], now: impl FnOnce() -> Result<Current, String>) -> Trust {
    let target = scip_stamp::target(path);
    let stamp = match scip_stamp::found(path) {
        Found::Nothing => return Trust::Unstamped,
        Found::Foreign(what) => {
            return Trust::Refused(format!(
                "{what}: delete it, and stamp the index again if it should have a stamp"
            ))
        }
        Found::Stamp(stamp) => stamp,
    };
    if !scip_stamp::is_stamp_of(&stamp, bytes) {
        return Trust::OtherIndex;
    }
    let now = match now() {
        Ok(now) => now,
        Err(e) => return Trust::Refused(format!("{target} cannot be checked: {e}")),
    };
    let names = scip_stamp::changed(&stamp, &now.documents, &now.settings);
    match names.is_empty() {
        true => Trust::Fits,
        false => Trust::Changed(names),
    }
}

/// The files a stamp of an index covers, and their hashes now.
struct Current {
    covered: Covered,
    documents: Hashes,
    settings: Hashes,
}

/// What a stamp of the index `read` covers, as it is now.
/// Operation: cover, then hash, own calls.
fn current(read: &ReadIndex) -> Result<Current, String> {
    let covered = covered(&read.base, &read.documents)?;
    let documents = hashes(&covered.documents)?;
    let mut settings = hashes(&covered.settings)?;
    settings.0.extend(covered.links.clone());
    Ok(Current {
        covered,
        documents,
        settings,
    })
}

/// The folder of the index at `path`, resolved.
/// Operation: path arithmetic.
fn index_folder(path: &str) -> PathBuf {
    let folder = Path::new(path)
        .parent()
        .filter(|p| !p.as_os_str().is_empty());
    let folder = folder.unwrap_or(Path::new("."));
    folder.canonicalize().unwrap_or_else(|_| lexical(folder))
}

/// The `names` of a stamp, relative to `base` (cargo's own settings by
/// their name), as the analysis of `root` names those files.
/// Operation: map and sort, own call in the closure.
fn shown_again(base: &Path, root: &Path, names: Vec<String>) -> Vec<String> {
    let shown = shown_from(root);
    let show = |name: &String| match name.starts_with("$CARGO_HOME/") {
        true => name.clone(),
        false => shown(&base.join(name)),
    };
    let mut names: Vec<String> = names.iter().map(show).collect();
    names.sort();
    names
}

/// How a file under `root` or outside of it is named: below the root by its
/// path from there. A file analysed alone is the root itself and goes by the
/// name the analysis gives it, however it arrived (as analysed or from the
/// index).
/// Operation: path arithmetic, no own calls.
pub(super) fn shown_from(root: &Path) -> impl Fn(&Path) -> String + '_ {
    let full_root = root.canonicalize().unwrap_or_default();
    let plain_root = lexical(root);
    let alone = super::filesystem::display_path(root, root);
    move |file: &Path| {
        // However the root and the file are spelled (`.`, `src/..`, a full
        // path), one file has one name.
        let canonical = file.canonicalize().ok();
        let plain = lexical(file);
        let below = plain.strip_prefix(&plain_root).ok();
        let below = below.or_else(|| plain.strip_prefix(&full_root).ok());
        let below = below.or_else(|| canonical.as_deref()?.strip_prefix(&full_root).ok());
        match below {
            Some(rest) if rest.as_os_str().is_empty() => alone.clone(),
            Some(rest) => super::filesystem::slashed(rest),
            None => super::filesystem::slashed(&plain),
        }
    }
}
