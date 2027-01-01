//! Reading a SCIP index: the file in which `rust-analyzer scip` writes down
//! which declaration each name in the code means.
//!
//! The format is protobuf. Only five of its messages are needed, so the fields
//! are read here instead of through a generated reader. What is not known is
//! stepped over; a file that is no index at all is an error.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::protobuf::{fields, Field};
use super::scip_inputs::{newer_inputs, read_one};

/// Who uses what, as far as the index knows.
#[derive(Debug, Default)]
pub struct ScipIndex {
    /// The places of each file, in the order of the file.
    documents: HashMap<String, Vec<Occurrence>>,
    symbols: Vec<String>,
    ids: HashMap<String, SymbolId>,
    /// What is printed about a symbol, `pub fn len(&self) -> usize`, which may
    /// differ from build to build.
    signatures: HashMap<SymbolId, BTreeSet<String>>,
    /// The same for what is local to a function: `let key: ClaimKey`.
    of_locals: Vec<String>,
    /// What one index declares at two places: `fn walk` inside `fn walk`.
    twice: HashSet<SymbolId>,
    /// The files that have changed since.
    pub outdated: Vec<String>,
    /// The indexes made from other code.
    pub foreign: Vec<String>,
    /// Why an index is not used where the file beside it that would be its
    /// stamp cannot vouch for it: a sentence each.
    pub refused: Vec<String>,
}

/// The number of a symbol in its index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SymbolId(usize);

/// A place where a name stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Occurrence {
    /// Counted from 1.
    pub line: usize,
    /// The first and the last byte in the line, counted from 0, the last one
    /// not included.
    pub start: usize,
    pub end: usize,
    /// What the name means, `None` for something local to a function.
    pub symbol: Option<SymbolId>,
    /// Which text of `of_locals` is about it.
    local: Option<usize>,
    /// Whether it is declared here.
    pub defines: bool,
}

impl ScipIndex {
    /// Read the indexes at `paths` into one. Each is of another build, so a place
    /// may have a meaning in one only, or several. The files are named as seen
    /// from `root`, the directory under analysis, in which `analysed` lie.
    /// `built_from`: what cargo says the workspace is built from, where it
    /// was asked (`CargoTargets::built_from`).
    /// Operation: read, decode, compare the times, own calls in closures.
    pub fn read(
        paths: &[String],
        root: &Path,
        analysed: &[PathBuf],
        built_from: Option<&[PathBuf]>,
    ) -> Result<Self, String> {
        let mut reader = Reader::default();
        let mut foreign = Vec::new();
        let mut outdated = Vec::new();
        let mut refused = Vec::new();
        for path in paths {
            let read = read_one(&mut reader, path, root)?;
            match newer_inputs(path, root, analysed, &read, built_from) {
                Ok(newer) => outdated.extend(newer),
                Err(why) => refused.push(why),
            }
            foreign.extend(read.files.is_empty().then(|| path.clone()));
        }
        outdated.sort();
        outdated.dedup();
        Ok(Self {
            outdated,
            foreign,
            refused,
            ..reader.index
        })
    }

    /// The places in `file`, `None` if the index does not know the file.
    /// Trivial: lookup.
    pub fn places(&self, file: &str) -> Option<&[Occurrence]> {
        self.documents.get(file).map(Vec::as_slice)
    }

    /// Trivial: iteration.
    pub fn files(&self) -> impl Iterator<Item = (&str, &[Occurrence])> {
        let files = self.documents.iter();
        files.map(|(file, places)| (file.as_str(), places.as_slice()))
    }

    /// The full name of a symbol: package, version and path.
    /// Trivial: lookup.
    pub fn symbol(&self, id: SymbolId) -> &str {
        &self.symbols[id.0]
    }

    /// What is printed about the name at this place, by any of the indexes.
    /// Operation: two lookups, no own calls.
    pub fn signatures(&self, place: &Occurrence) -> impl Iterator<Item = &str> {
        let of_symbol = place.symbol.and_then(|id| self.signatures.get(&id));
        let of_local = place.local.and_then(|local| self.of_locals.get(local));
        let all = of_symbol.into_iter().flatten().chain(of_local);
        all.map(String::as_str)
    }

    /// Trivial: lookup.
    pub fn is_declared_twice(&self, id: SymbolId) -> bool {
        self.twice.contains(&id)
    }

    /// Operation: lookup, no own calls.
    pub fn find(&self, symbol: &str) -> Option<SymbolId> {
        self.ids.get(symbol).copied()
    }
}

/// The numbers of the fields read, by message.
mod index {
    pub(super) const METADATA: u64 = 1;
    pub(super) const DOCUMENT: u64 = 2;
}
mod metadata {
    pub(super) const PROJECT_ROOT: u64 = 3;
}
mod document {
    pub(super) const PATH: u64 = 1;
    pub(super) const OCCURRENCE: u64 = 2;
    pub(super) const SYMBOL: u64 = 3;
}
mod symbol {
    pub(super) const NAME: u64 = 1;
    pub(super) const SIGNATURE: u64 = 7;
    /// The field of the signature that holds its text.
    pub(super) const TEXT: u64 = 5;
}
mod occurrence {
    pub(super) const RANGE: u64 = 1;
    pub(super) const SYMBOL: u64 = 2;
    pub(super) const ROLES: u64 = 3;
    /// The bit of `ROLES` that says the symbol is declared here.
    pub(super) const DEFINITION: u64 = 1;
}

/// Builds the index document by document.
#[derive(Default)]
pub(crate) struct Reader {
    pub(crate) index: ScipIndex,
    /// What the index being read has declared so far.
    declared: HashSet<SymbolId>,
    /// The folder the index last read was made in, where it names one that
    /// exists: what its file names are relative to.
    pub(crate) project: Option<PathBuf>,
    /// Where the stamp of the index to read says its project lies: taken
    /// before the folder the index names, as a project moves with its index.
    pub(crate) stamped_base: Option<PathBuf>,
    /// The names of the documents of the index last read, as it gives them.
    pub(crate) documents: Vec<String>,
}

impl Reader {
    /// Add what stands in the file of one index. The files it knows and that
    /// exist: none, if it is one of other code than that under `root`.
    /// Operation: one pass over the messages, own calls in closures.
    pub(crate) fn read(&mut self, bytes: &[u8], root: &Path) -> Result<Vec<PathBuf>, String> {
        let not_an_index = || "it is not a SCIP index; write one with `rust-analyzer scip .`";
        let read = |bytes| fields(bytes).ok_or_else(not_an_index);
        let message = read(bytes)?;
        let metadata = message.iter().find_map(|f| f.message(index::METADATA));
        let metadata = read(metadata.ok_or_else(not_an_index)?)?;
        let project = metadata.iter().find_map(|f| f.text(metadata::PROJECT_ROOT));
        let project = Path::new(project.unwrap_or_default().trim_start_matches("file://"));
        let names_a_project = !project.as_os_str().is_empty();
        let documents = || message.iter().filter_map(|f| f.message(index::DOCUMENT));
        let stamped = self
            .stamped_base
            .take()
            .and_then(|base| base.canonicalize().ok());
        let project = stamped
            .or_else(|| project.canonicalize().ok())
            .or_else(|| moved_to(documents(), root));
        // A project the index names that is gone, and no one folder that holds
        // its files: it cannot be told where its names belong.
        let place = match (&project, names_a_project) {
            (None, true) => Placement::Elsewhere,
            _ => Placement::of(project.as_deref(), root),
        };
        let base = project.as_deref().unwrap_or(root);
        self.declared.clear();
        self.project = project.clone();
        let mut names = Vec::new();
        let mut add = |document| self.add(document, &place);
        let mut files = Vec::new();
        for document in documents() {
            let path = add(document).ok_or_else(not_an_index)?;
            files.push(base.join(path));
            names.push(path.to_string());
        }
        self.documents = names;
        files.retain(|file| file.exists() && !matches!(place, Placement::Elsewhere));
        Ok(files)
    }

    /// The file the document is about, as the index names it. `None` if the
    /// message cannot be read.
    /// Operation: field dispatch, own calls in closures.
    fn add<'a>(&mut self, message: &'a [u8], place: &Placement) -> Option<&'a str> {
        let message = fields(message)?;
        let path = message.iter().find_map(|f| f.text(document::PATH))?;
        let occurrences = message.iter();
        let occurrences = occurrences.filter_map(|f| f.message(document::OCCURRENCE));
        let name = place.seen_from_root(&super::filesystem::slashed_text(path));
        let mut places = self.index.documents.remove(&name).unwrap_or_default();
        let symbols = message.iter();
        let symbols = symbols.filter_map(|f| f.message(document::SYMBOL));
        let locals = self.add_signatures(symbols)?;
        for message in occurrences {
            let place = self.occurrence(&fields(message)?, &locals);
            let declared = place.filter(|place| place.defines);
            if let Some(id) = declared.and_then(|place| place.symbol) {
                let is_second = !self.declared.insert(id);
                self.index.twice.extend(is_second.then_some(id));
            }
            places.extend(place);
        }
        places.sort();
        places.dedup();
        self.index.documents.insert(name, places);
        Some(path)
    }

    /// Take in what is printed about the symbols of a document, and say where that
    /// about its locals went. Without a capital letter it names no type.
    /// Operation: field dispatch, own calls in closures.
    fn add_signatures<'a>(
        &mut self,
        symbols: impl Iterator<Item = &'a [u8]>,
    ) -> Option<HashMap<&'a str, usize>> {
        let read = |bytes| fields(bytes);
        let mut id_of = |name| self.id_of(name);
        let mut locals = HashMap::new();
        let mut of_symbols = Vec::new();
        let mut of_locals = Vec::new();
        for message in symbols {
            let message = read(message)?;
            let name = message.iter().find_map(|f| f.text(symbol::NAME));
            let printed = message.iter().find_map(|f| f.message(symbol::SIGNATURE));
            let printed = read(printed.unwrap_or_default())?;
            let text = printed.iter().find_map(|f| f.text(symbol::TEXT));
            let (Some(name), Some(text)) = (name, text) else {
                continue;
            };
            if name.starts_with("local ") {
                let names_a_type = text.contains(|c: char| c.is_uppercase());
                locals.extend(names_a_type.then_some((name, of_locals.len())));
                of_locals.extend(names_a_type.then(|| text.to_string()));
            } else {
                of_symbols.push((id_of(name), text.to_string()));
            }
        }
        let before = self.index.of_locals.len();
        locals.values_mut().for_each(|at| *at += before);
        self.index.of_locals.extend(of_locals);
        for (id, text) in of_symbols {
            self.index.signatures.entry(id).or_default().insert(text);
        }
        Some(locals)
    }

    /// `None` for what is not a name in one line: a whole file, as a module is
    /// declared. That may be one line, or none.
    /// Operation: field dispatch, own calls in closures.
    fn occurrence(
        &mut self,
        message: &[Field<'_>],
        locals: &HashMap<&str, usize>,
    ) -> Option<Occurrence> {
        let range = message.iter().find_map(|f| f.numbers(occurrence::RANGE))?;
        let &[line, start, end] = range.as_slice() else {
            return None;
        };
        let name = message.iter().find_map(|f| f.text(occurrence::SYMBOL))?;
        let roles = message.iter().find_map(|f| f.number(occurrence::ROLES));
        let is_local = name.starts_with("local ");
        let defines = roles.unwrap_or_default() & occurrence::DEFINITION != 0;
        if defines && name.ends_with('/') && (line, start) == (0, 0) {
            return None;
        }
        Some(Occurrence {
            line: line.checked_add(1)?,
            start,
            end,
            symbol: (!is_local).then(|| self.id_of(name)),
            local: locals.get(name).copied(),
            defines,
        })
    }

    /// Operation: lookup or insert, no own calls.
    fn id_of(&mut self, name: &str) -> SymbolId {
        if let Some(&id) = self.index.ids.get(name) {
            return id;
        }
        let id = SymbolId(self.index.symbols.len());
        self.index.symbols.push(name.to_string());
        self.index.ids.insert(name.to_string(), id);
        id
    }
}

/// Where a project whose folder is gone lies now (a checkout elsewhere, a
/// cache): the one folder at or above `root` below which every file the
/// `documents` name exists. None where no folder or more than one holds them
/// all: a package inside the project may have files of the same names, and
/// taking the nearest took it for the project.
/// Operation: test each folder, own calls in closures.
fn moved_to<'a>(documents: impl Iterator<Item = &'a [u8]>, root: &Path) -> Option<PathBuf> {
    let path = |document: &'a [u8]| {
        let fields = fields(document)?;
        fields.iter().find_map(|f| f.text(document::PATH))
    };
    let paths: Vec<&str> = documents.filter_map(path).collect();
    let root = root.canonicalize().ok()?;
    let holds_all =
        |folder: &&Path| !paths.is_empty() && paths.iter().all(|p| folder.join(p).is_file());
    let mut holding = root.ancestors().filter(holds_all);
    let found = holding.next()?;
    holding.next().is_none().then(|| found.to_path_buf())
}

/// Where the directory under analysis lies, seen from the one that was indexed.
enum Placement {
    /// Below it, at this path; `alone` is the name a file analysed on its
    /// own goes by (`filesystem::display_path`), the analysis's name for it.
    Below {
        at: String,
        alone: String,
    },
    /// Above it, and this is the way back down.
    Above(String),
    Same,
    /// Beside it: the index is of other code.
    Elsewhere,
}

impl Placement {
    /// If either directory is not there, the index was made elsewhere, and its
    /// paths are taken as they are.
    /// Operation: two prefix tests, no own calls.
    fn of(project: Option<&Path>, root: &Path) -> Self {
        let alone = super::filesystem::display_path(root, root);
        let (Some(project), Ok(root)) = (project, root.canonicalize()) else {
            return Self::Same;
        };
        let slashed = super::filesystem::slashed;
        match (root.strip_prefix(project), project.strip_prefix(&root)) {
            (Ok(below), Err(_)) => Self::Below {
                at: slashed(below),
                alone,
            },
            (Err(_), Ok(above)) => Self::Above(format!("{}/", slashed(above))),
            (Ok(_), Ok(_)) => Self::Same,
            (Err(_), Err(_)) => Self::Elsewhere,
        }
    }

    /// A file outside the directory under analysis keeps its path, behind `../`,
    /// because what it uses is in use. One file analysed alone goes by the
    /// name the analysis gives it.
    /// Operation: one match, no own calls.
    fn seen_from_root(&self, path: &str) -> String {
        match self {
            Self::Below { at, alone } if path == at => alone.clone(),
            Self::Below { at, .. } => path
                .strip_prefix(at.as_str())
                .and_then(|path| path.strip_prefix('/'))
                .map_or_else(|| format!("../{path}"), str::to_string),
            Self::Above(way) => format!("{way}{path}"),
            Self::Same | Self::Elsewhere => path.to_string(),
        }
    }
}
