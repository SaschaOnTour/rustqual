//! What the call graph (`dot`) draws: an edge to each function a call
//! reaches as the analysis resolves it (`FunctionAnalysis.callees`), the
//! resolution leaf reclassification and `qual:recursive` read too.

use super::analysed_files;

/// Every edge of `files` as `caller -> callee`, each named by its file and
/// qualified name, sorted.
fn edges_in(files: &[(&str, &str)]) -> Vec<String> {
    let result = analysed_files(files);
    let at = |file: &str, line: usize, column: usize| {
        let f = result
            .results
            .iter()
            .find(|f| f.file == file && f.line == line && f.column == column)
            .expect("a callee is an analysed function");
        format!("{}:{}", f.file, f.qualified_name)
    };
    let mut edges: Vec<String> = result
        .results
        .iter()
        .flat_map(|f| {
            let from = format!("{}:{}", f.file, f.qualified_name);
            let to = f.callees.iter().map(|c| at(&c.file, c.line, c.column));
            to.map(move |to| format!("{from} -> {to}"))
                .collect::<Vec<_>>()
        })
        .collect();
    edges.sort();
    edges.dedup();
    edges
}

/// A case: what it shows, its files, and the edges it draws.
type Case = (
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static [&'static str],
);

const CASES: &[Case] = &[
    // `Self::f` is the `f` of the caller's own `impl`, wherever it stands:
    // not that of another impl of the type in the caller's file; in a
    // generic `impl` it is the `f` of the type, every impl of it.
    (
        "self_own_impl",
        &[
            ("src/lib.rs", "pub mod a;\npub mod b;\npub struct G<T>(pub T);\n"),
            ("src/a.rs", "use crate::G;\nimpl G<u8> { pub fn run() -> u8 { Self::f() } }\nimpl G<u16> { pub fn f() -> u8 { 1 } }\n"),
            ("src/b.rs", "use crate::G;\nimpl G<u8> { pub fn f() -> u8 { 2 } }\n"),
        ],
        &["src/a.rs:G<u8>::run -> src/b.rs:G<u8>::f"],
    ),
    // A method call reaches only what takes `self`, of the caller's own
    // type first; of two types of one name, the caller's file's.
    (
        "method_own_type",
        &[
            ("src/lib.rs", "pub mod a;\npub mod b;\n"),
            ("src/a.rs", "pub struct A;\nimpl A { pub fn run(&self) -> u8 { self.f() } pub fn f(&self) -> u8 { 1 } pub fn g() -> u8 { 2 } }\npub struct B;\nimpl B { pub fn f(&self) -> u8 { 3 } }\npub fn free(b: &B) -> u8 { b.f() + std::convert::identity(b).g() }\n"),
            ("src/b.rs", "pub struct A;\nimpl A { pub fn f(&self) -> u8 { 4 } pub fn g(&self) -> u8 { 5 } }\n"),
        ],
        &[
            "src/a.rs:A::run -> src/a.rs:A::f",
            "src/a.rs:free -> src/a.rs:A::f",
            "src/a.rs:free -> src/a.rs:B::f",
            "src/a.rs:free -> src/b.rs:A::g",
        ],
    ),
    // A path reaches what its module declares, not a namesake of the
    // caller's file; the type's name names no arguments, so it reaches every
    // `impl` of that type there.
    (
        "path_module",
        &[
            ("src/lib.rs", "pub mod a;\npub mod other;\npub fn f() -> u8 { 0 }\n"),
            ("src/a.rs", "pub struct B<T>(pub T);\nimpl<T> B<T> { pub fn mk() -> u8 { 1 } }\npub fn f() -> u8 { 2 }\npub struct G<T>(pub T);\nimpl G<u8> { pub fn mk() -> u8 { 3 } }\nimpl G<u16> { pub fn mk() -> u8 { 4 } }\n"),
            ("src/other.rs", "pub fn f() -> u8 { 5 }\npub fn outside() -> u8 { crate::a::B::<u8>::mk() + crate::a::f() + crate::a::G::mk() }\n"),
        ],
        &[
            "src/other.rs:outside -> src/a.rs:B<T>::mk",
            "src/other.rs:outside -> src/a.rs:G<u16>::mk",
            "src/other.rs:outside -> src/a.rs:G<u8>::mk",
            "src/other.rs:outside -> src/a.rs:f",
        ],
    ),
    // A call no `.rs` file can place (files the module tree does not reach)
    // reaches every function of its name, from one of them that file's; a
    // call to nothing analysed draws no edge.
    (
        "unplaced",
        &[
            ("a.rs", "pub fn helper() -> u8 { 1 }\npub fn here() -> u8 { helper() + nowhere() }\n"),
            ("b.rs", "pub fn helper() -> u8 { 2 }\n"),
            ("c.rs", "pub fn run() -> u8 { helper() }\n"),
        ],
        &["a.rs:here -> a.rs:helper", "c.rs:run -> a.rs:helper", "c.rs:run -> b.rs:helper"],
    ),
    // A call through an import, an alias or a module alias reaches what the
    // import names (R4-13).
    (
        "import",
        &[(
            "src/lib.rs",
            "pub mod m { pub fn a() -> u8 { 1 } }\npub mod n { pub fn a() -> u8 { 2 } }\nuse crate::m::a as invoke;\nuse crate::m as alias;\npub fn run() -> u8 { invoke() + alias::a() }\npub fn a() -> u8 { 3 }\n",
        )],
        &["src/lib.rs:run -> src/lib.rs:m::a"],
    ),
];

/// Each call draws an edge to what it reaches.
#[test]
fn each_call_draws_what_it_reaches() {
    let failed: Vec<String> = CASES
        .iter()
        .filter_map(|(name, files, expected)| {
            let found = edges_in(files);
            (found != *expected).then(|| format!("{name}: {found:?}, expected {expected:?}"))
        })
        .collect();
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}
