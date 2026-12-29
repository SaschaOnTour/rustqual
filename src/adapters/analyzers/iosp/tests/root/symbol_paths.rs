//! What a coverage report can match a function by: the names rustc writes
//! in front of its own, and the lines its header spans (#89 R3-06 to R3-08).

use super::*;

/// The names in front of `name` (the one declared at `line`), joined.
fn path_of(results: &[FunctionAnalysis], name: &str) -> String {
    let found = results.iter().find(|f| f.name == name);
    let found = found.unwrap_or_else(|| panic!("{name} not analysed"));
    found.symbol_path.join("::")
}

#[test]
fn every_function_knows_the_names_in_front_of_it() {
    let code = "
        mod m {
            pub struct B<X>(X);
            pub trait T { fn d(&self) {} }
            impl B<u8> { pub fn q(&self) {} }
            impl<X> T for B<X> { fn t(&self) {} }
            impl dyn T { pub fn r(&self) {} }
            pub trait U { fn u(&self); }
            impl<X> U for X { fn u(&self) {} }
            pub fn run() {
                fn leaf() {}
                struct L;
                impl L { fn own() {} }
            }
        }
    ";
    let results = parse_and_analyze(code);
    let cases = [
        ("q", "m::B"),
        ("d", "m::T"),
        ("t", "m::B::T"),
        ("r", "m::T"),
        // The type of a blanket `impl` is any type: no name of it is known.
        ("u", "m::U"),
        ("run", "m"),
        ("leaf", "m::run"),
        ("own", "m::run::L"),
    ];
    for (name, expected) in cases {
        assert_eq!(path_of(&results, name), expected, "{name}");
    }
}

#[test]
fn a_header_spans_the_lines_from_its_first_word_to_the_name() {
    let code = "#[inline]\npub\nfn q() {}\nfn r() {}\npub(crate) const\nfn s() {}";
    let results = parse_and_analyze(code);
    let above = |name: &str| {
        results
            .iter()
            .find(|f| f.name == name)
            .unwrap()
            .header_above
    };
    assert_eq!((above("q"), above("r"), above("s")), (1, 0, 1));
}
