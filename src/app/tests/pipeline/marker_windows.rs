//! End to end: a marker belongs to the item directly below it (#52), however
//! many attributes stand between, and reaches no other one.

use super::analysed_as;
use crate::domain::findings::DryFindingKind;

/// The names DRY-002 and DRY-006 report in `code`, and the number of markers
/// reported as silencing nothing.
fn dead_and_stale(code: &str) -> (usize, usize) {
    let result = analysed_as("src/lib.rs", code);
    let is_dead = |kind: &DryFindingKind| {
        matches!(
            kind,
            DryFindingKind::DeadCodeUncalled
                | DryFindingKind::DeadCodeTestOnly
                | DryFindingKind::DeadTypeUnused
                | DryFindingKind::DeadTypeTestOnly
        )
    };
    let dead = result.findings.dry.iter().filter(|f| is_dead(&f.kind));
    (dead.count(), result.findings.orphan_suppressions.len())
}

/// The marker holds for the item it stands above.
const ATTACHED: &[&str] = &[
    "// qual:api\npub fn a() {}",
    "// qual:api\n// Why it is there.\n// And more.\n// And more.\npub fn a() {}",
    "// qual:api\n#[inline]\n#[must_use]\n#[doc(hidden)]\n#[cold]\npub fn a() -> u8 { 1 }",
    "// qual:api\n#[derive(\n    Debug,\n    Clone,\n    Copy,\n)]\npub struct A;",
    "/// What it is.\n// qual:api\n/// More of it.\n#[inline]\npub fn a() {}",
    "// qual:api\n/* Why. */\npub fn a() {}",
    "// qual:api\n/* Why.\n   And more. */\npub fn a() {}",
    "// qual:api\n/* Why. */ pub fn a() {}",
    "// qual:api\n/* Why.\n   More. */ /* And more. */ pub fn a() {}",
    "// qual:api\n/* Why /* nested */ still. */\npub fn a() {}",
    "// qual:api\n/* Why /* nested */\n still. */\npub fn a() {}",
    "// qual:api\n/** What.\n    And.\n    And.\n    And.\n    And. */\npub fn a() {}",
    "// qual:api\n\npub fn a() {}",
    "// qual:api\n\n// Another comment.\npub fn a() {}",
    "#[inline]\n// qual:api\npub fn a() {}",
    "// qual:api\npub const A: u8 = 1;",
    "// qual:api\npub\nfn a() {}",
];

#[test]
fn a_marker_holds_for_the_item_directly_below() {
    for code in ATTACHED {
        assert_eq!(dead_and_stale(code), (0, 0), "{code}");
    }
}

/// It stands above something no dead-code check judges, so the function next
/// to it is reported, and so is the marker.
const NOT_ATTACHED: &[&str] = &[
    "// qual:api\npub use std::fmt as b;\n\npub fn entry() {}",
    "// qual:api\nuse std::fmt;\npub fn entry() {}",
    "// qual:api\nmod m {}\npub fn entry() {}",
    "// qual:api\npub mod m {\n    pub fn entry() {}\n}",
    "// qual:api\npub trait T {}\npub fn entry() {}",
    "// qual:api\nimpl Iterator for u8 {}\npub fn entry() {}",
    "// qual:api\nmacro_rules! m { () => {} }\npub fn entry() {}",
    "pub fn entry() {\n    // qual:api\n    let x = 1;\n}",
    "pub fn entry() {}\n// qual:api",
];

#[test]
fn a_marker_above_something_else_is_reported_and_excuses_nothing() {
    for code in NOT_ATTACHED {
        assert_eq!(dead_and_stale(code), (1, 1), "{code}");
    }
}

#[test]
fn a_marker_does_not_reach_the_next_item() {
    for code in [
        "// qual:api\npub fn a() {}\npub fn entry() {}",
        "// qual:api\npub const A: u8 = 1;\npub fn entry() {}",
        "pub enum S {\n    // qual:api\n    A,\n}\npub fn a(_: S) {}",
    ] {
        let (dead, _) = dead_and_stale(code);
        assert_eq!(dead, 1, "{code}");
    }
}

/// The complexity findings left open, and the stale markers.
fn complexity_and_stale(code: &str) -> (usize, usize) {
    let findings = analysed_as("src/main.rs", code).findings;
    let open = findings.complexity.iter().filter(|f| !f.common.suppressed);
    (open.count(), findings.orphan_suppressions.len())
}

#[test]
fn an_allow_silences_the_item_below_and_no_other() {
    let of = |above: &str, a: &str, b: &str| {
        format!(
            "{above}\nfn a() -> u32 {{ {a} }}\nfn b() -> u32 {{ {b} }}\nfn main() {{ a(); b(); }}"
        )
    };
    let allow = "// qual:allow(complexity, magic_numbers) reason: \"x\"";
    let is_unsafe = "if c { return 0; } unsafe { f() }";
    for (code, expected) in [
        (of(allow, "let x = g(); x * 815", "1"), (0, 0)),
        (of(allow, "1", "let x = g(); x * 815"), (1, 1)),
        (
            of(
                &format!("{allow}\nuse std::fmt;"),
                "let x = g(); x * 815",
                "1",
            ),
            (1, 1),
        ),
        (
            of(
                &format!("{allow}\n#[inline]\n#[must_use]\n#[cold]\n#[doc(hidden)]"),
                "let x = g(); x * 815",
                "1",
            ),
            (0, 0),
        ),
        (of("// qual:allow(unsafe)", is_unsafe, "1"), (0, 0)),
        (
            of(
                "// qual:allow(unsafe)\n// Why.\n// Why.\n// Why.",
                is_unsafe,
                "1",
            ),
            (0, 0),
        ),
        (of("// qual:allow(unsafe)", "1", is_unsafe), (1, 0)),
    ] {
        assert_eq!(complexity_and_stale(&code), expected, "{code}");
    }
}

#[test]
fn an_allow_above_an_impl_covers_the_finding_at_its_method() {
    // BP-008 is reported at `fn from`, but it is the `impl` that is meant.
    let of = |between: &str| {
        format!(
            "pub struct A {{ a: String, b: String, c: String }}\n\
             pub struct B {{ a: String, b: String, c: String }}\n\
             // qual:allow(dry, boilerplate) reason: \"x\"\n{between}\
             impl From<&A> for B {{\n    fn from(a: &A) -> Self {{\n        \
             B {{ a: a.a.clone(), b: a.b.clone(), c: a.c.clone() }}\n    }}\n}}\n"
        )
    };
    let open_and_stale = |code: &str| {
        let findings = analysed_as("src/lib.rs", code).findings;
        let is_open = |f: &&crate::domain::findings::DryFinding| {
            f.kind == DryFindingKind::Boilerplate && !f.common.suppressed
        };
        let open = findings.dry.iter().filter(is_open).count();
        (open, findings.orphan_suppressions.len())
    };
    assert_eq!(open_and_stale(&of("")), (0, 0));
    assert_eq!(open_and_stale(&of("pub const C: u8 = 1;\n")), (1, 1));
}

/// The open structural findings of `code` and the markers silencing nothing.
fn structural_and_stale(code: &str) -> (usize, usize) {
    let findings = analysed_as("src/lib.rs", code).findings;
    let open = findings.coupling.iter().filter(|f| !f.common.suppressed);
    (open.count(), findings.orphan_suppressions.len())
}

#[test]
fn a_property_test_without_an_attribute_leaves_the_markers_of_the_file_alone() {
    // The pre-pass gives `prop_read` its `#[test]`, which stands nowhere.
    let of = |marker: &str| {
        format!(
            "//! Lib.\nuse std::any::Any;\n\npub fn read(value: &dyn Any) -> u32 {{\n    \
             let base = 1;\n    let twice = base + base;\n    let more = twice + base;\n    \
             {marker}\n    let hit = value.downcast_ref::<u32>();\n    \
             hit.map_or(more, |v| *v)\n}}\n\n#[cfg(test)]\nmod tests {{\n    use super::*;\n    \
             quickcheck! {{\n        fn prop_read(a: u32) -> bool {{ read(&a) == a }}\n    }}\n}}\n"
        )
    };
    assert_eq!(structural_and_stale(&of("")), (1, 0));
    let marker = "// qual:allow(coupling, deh) reason: \"x\"";
    assert_eq!(structural_and_stale(&of(marker)), (0, 0));
}

#[test]
fn an_allow_above_a_property_test_covers_it() {
    let open_and_stale = |marker: &str| {
        let code = format!(
            "pub fn entry() {{}}\n\n#[cfg(test)]\nmod tests {{\n    quickcheck! {{\n        \
             {marker}\n        fn prop(a: u32) -> bool {{ a == a }}\n    }}\n}}\n"
        );
        let findings = analysed_as("src/lib.rs", &code).findings;
        let open = findings
            .test_quality
            .iter()
            .filter(|f| !f.common.suppressed);
        (open.count(), findings.orphan_suppressions.len())
    };
    assert_eq!(open_and_stale(""), (1, 0));
    let marker = "// qual:allow(test_quality, no_sut) reason: \"x\"";
    assert_eq!(open_and_stale(marker), (0, 0));
}

#[test]
fn an_unsafe_allow_above_an_impl_covers_its_first_lines() {
    let code = "pub struct S;\n// qual:allow(unsafe)\nunsafe impl Tr for S {\n    \
                fn a(p: *const u8) -> u8 { if p.is_null() { return 0; } unsafe { *p } }\n}\n";
    let findings = analysed_as("src/lib.rs", code).findings;
    let is_unsafe = |f: &&crate::domain::findings::ComplexityFinding| {
        f.kind == crate::domain::findings::ComplexityFindingKind::Unsafe
    };
    assert_eq!(findings.complexity.iter().filter(is_unsafe).count(), 0);
}
