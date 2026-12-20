//! A marker on something that only its own ring uses (#56): without it the item
//! is reported, so it is not spent.

use super::{analysed_as, dead_and_stale};

/// `(code, how many are reported without the marker)`.
const RINGS: &[(&str, usize)] = &[
    ("MARK\npub fn walk(n: u8) { walk(n - 1) }", 1),
    ("MARK\npub fn a() { b(); }\nfn b() { a(); }", 1),
    ("MARK\npub struct A { b: B }\npub struct B { a: Option<Box<A>> }", 2),
    ("macro_rules! label { ($f:ident) => { stringify!($f) } }\nMARK\npub fn a() { label!(a); a() }", 1),
    ("// qual:api\npub struct S;\nimpl S {\n// qual:api\npub fn new() -> S { S }\nMARK\npub fn walk(&self) { self.walk(); }\n}", 1),
];

#[test]
fn a_marker_on_a_ring_is_needed() {
    for (code, dead) in RINGS {
        assert_eq!(
            dead_and_stale(&code.replace("MARK", "")),
            (*dead, 0),
            "{code}"
        );
        assert_eq!(
            dead_and_stale(&code.replace("MARK", "// qual:api")),
            (0, 0),
            "{code}"
        );
    }
}

#[test]
fn a_marker_on_each_of_a_ring_is_needed() {
    let code = "// qual:api\npub fn a() { b(); }\n// qual:api\npub fn b() { a(); }";
    assert_eq!(dead_and_stale(code), (0, 0));
}

#[test]
fn a_marker_on_a_ring_production_enters_is_spent() {
    let code = "// qual:api\npub fn walk(n: u8) { walk(n - 1) }\nfn main() { walk(1); }";
    assert_eq!(dead_and_stale(code), (0, 1));
    let code = "// qual:api\npub struct A { #[allow(dead_code)] b: Option<Box<A>> }\nfn main() { let a: A = f(); }";
    assert_eq!(dead_and_stale(code), (0, 1));
}

#[test]
fn only_what_can_be_named_from_outside_is_a_way_into_a_ring() {
    // `transform.paint()` is another crate's, which the name alone does not
    // tell. Moving `resolve` into the tests would break `paint`, and a
    // `qual:api` on it would be told that nobody outside can name it.
    let code = "pub struct Glyph;\nimpl Glyph {\npub fn paint(&self) { node::resolve(self); }\n}\n\
                mod node { pub fn resolve(n: &super::Glyph) { n.transform.paint(); } }\n\
                #[cfg(test)] mod tests { #[test] fn t() { super::glyph().paint(); } }";
    let findings = analysed_as("src/lib.rs", code).findings;
    let names = findings.dry.iter().filter_map(|f| match &f.details {
        crate::domain::findings::DryFindingDetails::DeadCode { qualified_name, .. } => {
            Some(qualified_name.as_str())
        }
        _ => None,
    });
    assert_eq!(names.collect::<Vec<_>>(), ["Glyph::paint"]);
}

#[test]
fn a_marker_on_a_ring_closed_through_an_alias_is_needed() {
    let code = "use B as Other;\nMARK\npub struct A { b: Other }\npub struct B { a: Box<A> }";
    assert_eq!(dead_and_stale(&code.replace("MARK", "")), (2, 0));
    assert_eq!(dead_and_stale(&code.replace("MARK", "// qual:api")), (0, 0));
}

#[test]
fn a_marker_on_a_ring_something_excused_is_in_is_spent() {
    // Without the marker nothing is reported: `kept` and `main` run anyway.
    for code in [
        "#[allow(dead_code)]\nfn kept() { a(); }\nMARK\npub fn a() { kept(); }",
        "fn main() { a(); }\nMARK\npub fn a() { main(); }",
        "#[allow(dead_code)]\nstruct Kept { a: Box<A> }\nMARK\npub struct A { #[allow(dead_code)] k: Kept }",
    ] {
        assert_eq!(dead_and_stale(&code.replace("MARK", "")), (0, 0), "{code}");
        let marked = code.replace("MARK", "// qual:api");
        assert_eq!(dead_and_stale(&marked), (0, 1), "{code}");
    }
}
