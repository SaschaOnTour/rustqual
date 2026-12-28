//! Module names that say nothing about their content (SRP-004): `utils`,
//! `misc`, `part2`. Such a name is usually where a too-long file was cut in
//! two, and it gives the next piece of code no reason to go elsewhere.

use crate::adapters::shared::crate_roots::crate_root_of;
use crate::config::sections::SrpConfig;
use std::collections::HashSet;

/// Cargo's target directories beside `src/`: each file directly in one is a
/// crate of its own, named after the example, bench or test.
const TARGET_DIRS: [&str; 3] = ["tests", "examples", "benches"];

/// The name of the module `path` declares, if it says nothing about its
/// content. Crate roots are not judged: their name is the binary's, the
/// example's or the test's, given in Cargo's terms. `package_roots` holds
/// the directories a crate root makes a package (`""` for the analysis root).
/// Integration: exemption + name + judgement.
pub(crate) fn topicless_module(
    path: &str,
    package_roots: &HashSet<String>,
    config: &SrpConfig,
) -> Option<String> {
    let judged = crate_root_of(path).is_none() && !is_target_file(path, package_roots);
    let name = module_name(path).filter(|_| judged)?;
    is_topicless(name, config).then(|| name.to_string())
}

/// The module's name: a file's stem, a `mod.rs`'s directory, `None` for
/// what declares no module of its own (`lib.rs`, `main.rs`, `build.rs`).
/// Operation: path splitting.
fn module_name(path: &str) -> Option<&str> {
    let mut segments = path.rsplit('/');
    let stem = segments.next()?.strip_suffix(".rs")?;
    match stem {
        "lib" | "main" | "build" => None,
        "mod" => segments.next(),
        stem => Some(stem),
    }
}

/// A file directly in a target directory of a package (`tests/part1.rs`,
/// `crates/x/examples/step1.rs`), or the `common/mod.rs` the Rust book puts
/// beside such files for their shared code. The directory holding the target
/// directory must be a package root, or not inside a `src/`. Where no root
/// is in the analysed set, as in a run over one file, any directory will do. A `tests` module inside `src/` is
/// an ordinary module.
/// Operation: segment matching.
fn is_target_file(path: &str, package_roots: &HashSet<String>) -> bool {
    let dir = path
        .strip_suffix("/common/mod.rs")
        .or_else(|| path.rsplit_once('/').map(|(dir, _)| dir))
        .unwrap_or("");
    let (above, target) = dir.rsplit_once('/').unwrap_or(("", dir));
    let unknown = package_roots.is_empty();
    let owned = unknown
        || package_roots.contains(above)
        || !above.split('/').any(|segment| segment == "src");
    TARGET_DIRS.contains(&target) && owned
}

/// Whether `name` says nothing: a word of `topicless_names`, alone or with a
/// number or letter; a word of `split_names` with one; a number alone. A
/// trailing `_tests` is cut off first.
/// Operation: name matching.
fn is_topicless(name: &str, config: &SrpConfig) -> bool {
    let core = name.strip_suffix("_tests").unwrap_or(name);
    let listed = |list: &[String], word: &str| list.iter().any(|w| w == word);
    let numbered = core.trim_end_matches(|c: char| c.is_ascii_digit());
    let lettered = core
        .rsplit_once('_')
        .filter(|(word, letter)| {
            !word.is_empty() && letter.len() == 1 && letter.chars().all(|c| c.is_ascii_lowercase())
        })
        .map(|(word, _)| word);
    let split = match (numbered.len() < core.len(), lettered) {
        (true, _) => Some(numbered.strip_suffix('_').unwrap_or(numbered)),
        (false, word) => word,
    };
    listed(&config.topicless_names, core)
        || split.is_some_and(|word| {
            word.is_empty()
                || listed(&config.topicless_names, word)
                || listed(&config.split_names, word)
        })
}
