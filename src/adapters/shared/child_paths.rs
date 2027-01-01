//! Resolving `mod name;` declarations to the file that implements them.
//!
//! One place owns rustc's file-layout rules. A module's children live in its
//! *module directory*: the declaring file's directory when that file is
//! `mod.rs` / `lib.rs` / `main.rs` or another crate root (a binary under
//! `src/bin/`, a test, example or bench target), otherwise a directory named after the
//! file's stem — extended by every inline `mod {}` block between the file's
//! top level and the declaration. `mod name;` is then `{dir}/{name}.rs` or
//! `{dir}/{name}/mod.rs`.
//!
//! `#[path = "…"]` overrides the name but not the base, and its base is the
//! one place the two chains differ: at a file's top level it is relative to
//! the *file's own directory*, inside an inline block to that block's module
//! directory. `..` and `.` segments are resolved, since the result is compared
//! against recorded paths as a string.
//!
//! Every pass that needs the module tree (cfg-test classification, external
//! reachability) resolves through this, so the rules cannot drift apart.

use super::crate_roots::{is_any_crate_root, package_roots_among};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The parsed set as `(path, ast)` pairs.
pub(crate) type ParsedRefs<'a> = [(&'a str, &'a syn::File)];

/// Resolves `mod name;` declarations to child file paths by probing the
/// candidate `{parent_dir}/{name}.rs` and `{parent_dir}/{name}/mod.rs`
/// locations against the set of known file paths.
pub(crate) struct ChildPathResolver<'a> {
    known_paths: HashSet<&'a str>,
    /// The files Cargo compiles as the root of a crate, which keep their
    /// modules beside them.
    crate_roots: HashSet<&'a str>,
    /// The files some `#[path]` loads: rustc keeps their modules beside them
    /// too, as for a `mod.rs`.
    by_path: HashSet<String>,
}

impl<'a> ChildPathResolver<'a> {
    /// Operation: two sets from the paths, own calls in closures.
    pub(crate) fn from_parsed(parsed: &'a ParsedRefs<'a>) -> Self {
        let paths = || parsed.iter().map(|(p, _)| *p);
        let packages = package_roots_among(paths());
        let is_root = |path: &&str| is_any_crate_root(path, &packages);
        let mut resolver = Self {
            known_paths: paths().collect(),
            crate_roots: paths().filter(is_root).collect(),
            by_path: HashSet::new(),
        };
        resolver.by_path = resolver.loaded_by_path(parsed);
        resolver
    }

    /// The files Cargo compiles as the root of a crate.
    /// Operation: iteration.
    pub(crate) fn crate_roots(&self) -> impl Iterator<Item = &str> + '_ {
        self.crate_roots.iter().copied()
    }

    /// The files a `mod` with a `#[path]` names and no plain `mod` does:
    /// one mounted both ways has its modules where each mount says, and the
    /// plain one is kept (a module looked for beside it was another file).
    /// Operation: one pass over the declarations, own calls in closures.
    fn loaded_by_path(&self, parsed: &ParsedRefs<'_>) -> HashSet<String> {
        let mut found = HashSet::new();
        let mut plain = HashSet::new();
        for (path, file) in parsed {
            for declared in super::cfg_test_files::external_mods(&file.items) {
                let inline = &declared.inline_stack;
                match path_attribute(&declared.item.attrs) {
                    Some(p) => found.extend(self.resolve_explicit_path(path, inline, &p)),
                    None => plain.extend(self.resolve(path, inline, declared.item)),
                }
            }
        }
        found.retain(|file| !plain.contains(file));
        found
    }

    /// Whether `path` keeps its modules beside it: a crate root, or a file
    /// some `#[path]` loads.
    /// Operation: two lookups.
    fn keeps_beside(&self, path: &str) -> bool {
        self.crate_roots.contains(path) || self.by_path.contains(path)
    }

    /// Resolve one `mod name;`. `inline_mods` names the inline `mod {}` blocks
    /// between the declaring file's top level and this declaration, outermost
    /// first — empty for a declaration at the file's top level.
    /// Integration: dispatch on the presence of a `#[path]`.
    pub(crate) fn resolve(
        &self,
        parent_path: &str,
        inline_mods: &[String],
        mod_item: &syn::ItemMod,
    ) -> Option<String> {
        // A raw identifier names its file without the `r#`: `mod r#type`
        // lives in `type.rs`, `mod r#type { mod x; }` puts `x` under `type/`.
        let inline: Vec<String> = inline_mods.iter().map(|m| unraw(m)).collect();
        match path_attribute(&mod_item.attrs) {
            Some(explicit) => self.resolve_explicit_path(parent_path, &inline, &explicit),
            None => {
                let name = unraw(&mod_item.ident.to_string());
                self.resolve_by_convention(parent_path, &inline, &name)
            }
        }
    }

    /// `#[path = "custom.rs"]` against the base rustc uses for its position.
    /// Integration: base + join, existence check delegated.
    fn resolve_explicit_path(
        &self,
        parent_path: &str,
        inline_mods: &[String],
        relative: &str,
    ) -> Option<String> {
        let is_root = self.keeps_beside(parent_path);
        let base = explicit_path_base(parent_path, inline_mods, is_root);
        self.first_known(&[join_lexical(&base, relative)])
    }

    /// Naming-convention resolution: try `{dir}/{name}.rs` then
    /// `{dir}/{name}/mod.rs` under the declaring module's directory.
    /// Integration: candidate construction, existence check delegated.
    fn resolve_by_convention(
        &self,
        parent_path: &str,
        inline_mods: &[String],
        mod_name: &str,
    ) -> Option<String> {
        let is_root = self.crate_roots.contains(parent_path);
        // A file loaded by `#[path]` may also be mounted the usual way: both
        // of its directories may hold the module.
        let beside = self.by_path.contains(parent_path) && !is_root;
        let dirs = [
            beside.then(|| module_dir(parent_path, inline_mods, true)),
            Some(module_dir(parent_path, inline_mods, is_root)),
        ];
        let candidates = dirs.into_iter().flatten().flat_map(|dir| {
            [
                join_lexical(&dir, &format!("{mod_name}.rs")),
                join_lexical(&dir.join(mod_name), "mod.rs"),
            ]
        });
        self.first_known(&candidates.collect::<Vec<_>>())
    }

    /// The first candidate that names a file in the parsed set.
    /// Operation: lookup over the candidates, no own calls.
    fn first_known(&self, candidates: &[String]) -> Option<String> {
        candidates
            .iter()
            .find(|c| self.known_paths.contains(c.as_str()))
            .cloned()
    }
}

/// The directory an inline `mod name { … }` opens for the modules in it: its
/// `#[path]`, or its name.
/// Operation: one choice, own call in the closure.
pub(crate) fn inline_dir(block: &syn::ItemMod) -> String {
    let explicit = || path_attribute(&block.attrs);
    explicit().unwrap_or_else(|| block.ident.to_string())
}

/// The directory a module's children live in: the declaring file's module
/// directory, extended by the inline `mod {}` blocks around the declaration.
/// `mod.rs` / `lib.rs` / `main.rs` and every other crate root (`is_root`:
/// `src/bin/tool.rs`, `tests/it.rs`) keep their own directory; any other
/// file opens one named after its stem.
/// Operation: path arithmetic, no own calls.
fn module_dir(parent_path: &str, inline_mods: &[String], is_root: bool) -> PathBuf {
    let parent = Path::new(parent_path);
    let opens_own_dir = !is_root
        && !parent
            .file_stem()
            .is_some_and(|s| s == "mod" || s == "lib" || s == "main");
    let mut dir = match opens_own_dir {
        true => parent.with_extension(""),
        false => parent.parent().unwrap_or(Path::new("")).to_path_buf(),
    };
    dir.extend(inline_mods);
    dir
}

/// The base a `#[path]` resolves against: the declaring file's own directory
/// at its top level, the surrounding inline block's module directory inside
/// one. The two coincide only for `mod.rs`-style files.
/// Operation: selects between two bases, own call hidden in the closure.
fn explicit_path_base(parent_path: &str, inline_mods: &[String], is_root: bool) -> PathBuf {
    let file_dir = Path::new(parent_path)
        .parent()
        .unwrap_or(Path::new(""))
        .to_path_buf();
    inline_mods
        .first()
        .map_or(file_dir, |_| module_dir(parent_path, inline_mods, is_root))
}

/// Join and resolve `.` / `..` textually: the result is compared against
/// recorded paths as a string, and `src/a/../shared/api.rs` never equals
/// `src/shared/api.rs`. Leading `..` segments are kept — dropping them could
/// fold a path that escapes the analysis root onto an unrelated file inside
/// it. Also normalises the separators `Path::join` produces on Windows.
/// Operation: fold over the segments, no own calls.
fn join_lexical(base: &Path, relative: &str) -> String {
    let joined = base.join(relative).to_string_lossy().replace('\\', "/");
    let mut out: Vec<&str> = Vec::new();
    for segment in joined.split('/') {
        match segment {
            "" | "." => {}
            ".." if matches!(out.last(), Some(last) if *last != "..") => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out.join("/")
}

/// Extract the string value of a `#[path = "..."]` attribute if present.
/// Operation: attribute lookup + literal parsing, no own calls.
fn path_attribute(attrs: &[syn::Attribute]) -> Option<String> {
    attrs.iter().find_map(|attr| {
        if !attr.path().is_ident("path") {
            return None;
        }
        match &attr.meta {
            syn::Meta::NameValue(nv) => match &nv.value {
                syn::Expr::Lit(expr_lit) => match &expr_lit.lit {
                    syn::Lit::Str(s) => Some(s.value()),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        }
    })
}

/// A module name as it appears in a file path: `r#type` → `type`.
/// Operation: prefix strip, no own calls.
fn unraw(name: &str) -> String {
    name.strip_prefix("r#").unwrap_or(name).to_string()
}
