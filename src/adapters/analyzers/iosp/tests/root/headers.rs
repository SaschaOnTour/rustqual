//! Where a coverage report places a function: at the first word of its
//! header, attributes left out (#89); without visibility at `const`,
//! `async`, `unsafe` or `extern`, where `llvm-cov` places it.

use super::*;

#[test]
fn a_header_starts_at_its_first_word() {
    let code = "#[inline]\npub\nfn q() {}\nfn r() {}\npub(crate) const\nfn s() {}\n#[test] fn t() {}\nimpl S { pub(crate) async fn u() {} }\ntrait T { unsafe fn v() {} }\n\
                const fn w() {}\nasync fn x() {}\nextern \"C\" fn y() {}\nimpl S { const fn z() {} }";
    let results = parse_and_analyze(code);
    let header = |name: &str| results.iter().find(|f| f.name == name).unwrap().header;
    let cases = [
        ("q", (2, 0)),
        ("r", (4, 0)),
        ("s", (5, 0)),
        ("t", (7, 8)),
        ("u", (8, 9)),
        ("v", (9, 10)),
        ("w", (10, 0)),
        ("x", (11, 0)),
        ("y", (12, 0)),
        ("z", (13, 9)),
    ];
    for (name, expected) in cases {
        assert_eq!(header(name), expected, "{name}");
    }
}
