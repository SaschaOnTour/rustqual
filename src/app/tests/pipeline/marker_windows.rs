//! End to end: a marker belongs to the item directly below it (#52), however
//! many attributes stand between, and reaches no other one.

use super::{analysed_as, dead_and_stale};
use crate::domain::findings::DryFindingKind;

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

/// A marker reaches the end of its item, not the end of the line: the next
/// item on that line is another one (`b` is judged on its own).
#[test]
fn a_marker_does_not_reach_the_next_item_on_its_line() {
    let api = [
        "// qual:api\npub fn a() {} pub fn b() {}",
        "// qual:api\npub fn a() {\n} pub fn b() {}",
    ];
    for code in api {
        assert_eq!(dead_and_stale(code), (1, 0), "{code}");
    }
}

#[test]
fn a_pinned_marker_does_not_excuse_the_next_item_on_its_line() {
    let allow = "// qual:allow(srp, max_parameters=2) reason: \"for a\"\n";
    let mut one_param = crate::config::Config::default();
    one_param.srp.max_parameters = 1;
    for code in [
        "pub fn a(x: u8, y: u8) {} pub fn b(x: u8, y: u8) {}",
        "pub fn a(x: u8, y: u8) {\n} pub fn b(x: u8, y: u8) {}",
    ] {
        let code = format!("// qual:api\n{allow}{code}");
        let found = super::open_findings(&code, one_param.clone());
        let of_b = |(rule, name): &(String, String)| rule.contains("param") && name == "b";
        assert!(found.iter().any(of_b), "{code}: {found:?}");
        assert!(
            !found.iter().any(|(_, name)| name == "a"),
            "{code}: {found:?}"
        );
    }
}

#[test]
fn a_marker_for_a_short_item_is_stale_beside_a_long_one() {
    let mut two_lines = crate::config::Config::default();
    two_lines.complexity.max_function_lines = 2;
    let code = "// qual:api\n// qual:allow(complexity, max_function_lines=4) reason: \"for a\"\n\
                pub fn a() {} pub fn b() {\n let x = 1;\n let _ = x;\n}";
    let found = super::open_findings(code, two_lines);
    let long_b =
        |(rule, message): &(String, String)| rule.contains("length") && message.contains('b');
    assert!(found.iter().any(long_b), "{found:?}");
    assert!(found.iter().any(|(rule, _)| rule == "orphan"), "{found:?}");
}

/// A local `use`, `struct` or `const` in a body holds no function of its own:
/// a marker above the function still reaches what follows it. An `fn` there
/// is an item of its own, but what follows it is the outer function's again.
#[test]
fn only_a_local_item_with_functions_cuts_a_marker() {
    let toml = r#"
        [architecture]
        enabled = true

        [[architecture.pattern]]
        name = "no_unwrap"
        forbidden_in = ["src/**"]
        forbid_method_call = ["unwrap"]
        reason = "return errors"
    "#;
    let mut config: crate::config::Config = toml::from_str(toml).expect("config");
    config.compile();
    let open = |local: &str| {
        let code = format!(
            "// qual:api\n// qual:allow(architecture, pattern) reason: \"checked\"\n\
             pub fn a(x: Option<u8>) -> u8 {{\n    {local}\n    x.unwrap()\n}}\n"
        );
        let files = super::parsed(&[("src/lib.rs", &code)]);
        let findings = crate::app::pipeline::run_analysis(files, &config).findings;
        let arch = findings
            .architecture
            .iter()
            .filter(|f| !f.common.suppressed)
            .count();
        (arch, findings.orphan_suppressions.len())
    };
    for local in [
        "use std::fmt as _;",
        "#[allow(dead_code)] struct L;",
        "const _: u8 = 1;",
    ] {
        assert_eq!(open(local), (0, 0), "{local}");
    }
    assert_eq!(open("fn b() {}"), (0, 0));
    // What the inner function does is its own: the marker covers `a` alone.
    assert_eq!(open("fn b(y: Option<u8>) -> u8 { y.unwrap() }"), (1, 0));
}

/// A finding without a column on the line where an inner function stands is
/// not taken for the inner function's: the marker above still excuses it.
#[test]
fn a_finding_without_a_column_beside_an_inner_function_is_the_outer_ones() {
    let of = |marker: &str| {
        format!(
            "//! Lib.\nuse std::any::Any;\n\n{marker}\npub fn read(value: &dyn Any) -> bool \
             {{ fn inner() {{}} inner(); value.downcast_ref::<u32>().is_some() }}\n"
        )
    };
    assert_eq!(structural_and_stale(&of("")), (1, 0));
    let marker = "// qual:allow(coupling, deh) reason: \"x\"";
    assert_eq!(structural_and_stale(&of(marker)), (0, 0));
}
