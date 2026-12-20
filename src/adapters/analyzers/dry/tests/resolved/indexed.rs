//! Code with the index rust-analyzer would write for it.
//!
//! A name the index knows is marked in the code: `‹len@b›` is a use of
//! `fn len` of package `b`, `‹+len@b›` its declaration. Anything but a function
//! says what it is: `‹+Shape=Shape#@b›`. `‹x=›` is local.

use crate::adapters::source::scip::{Reader, ScipIndex};
use crate::adapters::source::tests::scip_bytes::{document, index, occurrence};
use std::path::Path;

pub(crate) struct Indexed {
    pub(crate) parsed: Vec<(String, String, syn::File)>,
    pub(crate) index: ScipIndex,
}

impl Indexed {
    /// With a file that is not in the index.
    pub(crate) fn and_unknown(mut self, path: &str, source: &str) -> Self {
        let file = syn::parse_file(source).expect("parse");
        self.parsed
            .push((path.to_string(), source.to_string(), file));
        self
    }
}

pub(crate) fn indexed(files: &[(&str, &str)]) -> Indexed {
    indexed_for(&[files])
}

/// The same code with the marks of several builds.
pub(crate) fn indexed_for(builds: &[&[(&str, &str)]]) -> Indexed {
    let mut reader = Reader::default();
    let mut parsed = Vec::new();
    for files in builds {
        let mut documents = Vec::new();
        parsed.clear();
        for (path, code) in *files {
            let (source, names) = unmarked(code);
            documents.push(document(path, &names));
            let file = syn::parse_file(&source).unwrap_or_else(|e| panic!("{path}: {e}\n{source}"));
            parsed.push((path.to_string(), source, file));
        }
        let read = reader.read(&index("", &documents), Path::new("."));
        read.expect("an index");
    }
    Indexed {
        parsed,
        index: reader.index,
    }
}

/// The code without its marks, and the places they were at.
fn unmarked(code: &str) -> (String, Vec<Vec<u8>>) {
    let mut names = Vec::new();
    let mut plain = String::new();
    for (line, marked) in code.lines().enumerate() {
        let mut parts = marked.split('‹');
        let mut text = parts.next().unwrap_or_default().to_string();
        for part in parts {
            let (mark, rest) = part.split_once('›').expect("a closing mark");
            let defines = mark.starts_with('+');
            let (name, symbol) = symbol_in(mark.trim_start_matches('+'));
            let range = [line, text.len(), text.len() + name.len()].map(|n| n as u64);
            names.push(occurrence(&range, &symbol, defines));
            text = text + name + rest;
        }
        plain = plain + &text + "\n";
    }
    (plain, names)
}

fn symbol_in(mark: &str) -> (&str, String) {
    let (mark, package) = mark.split_once('@').unwrap_or((mark, ""));
    let function = || format!("{mark}().");
    let (name, path) = match mark.split_once('=') {
        Some((name, path)) => (name, path.to_string()),
        None => (mark, function()),
    };
    match package {
        "" => (name, "local 1".to_string()),
        _ => (
            name,
            format!("rust-analyzer cargo {package} 0.1.0 lib/{path}"),
        ),
    }
}
