//! The complexity checks ask every function, whatever IOSP makes of it.

use super::{analysed_as, analysed_files};
use crate::adapters::analyzers::iosp::Classification;
use crate::domain::findings::ComplexityFindingKind as Kind;
use crate::report::AnalysisResult;

/// `fn f` with `body`, made an integration, an operation and a trivial function
/// by what comes first.
fn of_each_kind(body: &str) -> [(&'static str, String); 3] {
    let code = |first: &str| format!("pub fn f(a: usize) {{\n{first}\n{body}\n}}\nfn own() {{}}");
    [
        ("integration", code("own();")),
        ("operation", code("if a > 1 { drop(a) }")),
        ("trivial", code("")),
    ]
}

/// The kinds reported for `f`.
pub(super) fn reported(result: &AnalysisResult) -> Vec<Kind> {
    let open = result.findings.complexity.iter();
    let open = open.filter(|f| !f.common.suppressed);
    open.map(|f| f.kind).collect()
}

/// What IOSP makes of `f`.
fn class_of_f(result: &AnalysisResult) -> &'static str {
    let f = result.results.iter().find(|fa| fa.name == "f");
    match f.map(|fa| &fa.classification) {
        Some(Classification::Integration) => "integration",
        Some(Classification::Operation) => "operation",
        Some(Classification::Trivial) => "trivial",
        _ => "something else",
    }
}

const LONG: &str = "println!();\n";

#[test]
fn each_check_asks_functions_of_each_kind() {
    let long = LONG.repeat(60);
    let nested = "let g = |a: usize| { if a > 1 { if a > 1 { if a > 1 { \
                  if a > 1 { if a > 1 { drop(a) } } } } } };";
    let branches = "if a > 1 { drop(a) }".repeat(16);
    let cognitive = format!("let g = |a: usize| {{ {branches} }};");
    for (body, kind) in [
        ("std::fs::read(\"a\").unwrap();", Kind::ErrorHandling),
        ("std::fs::read(\"a\").expect(\"b\");", Kind::ErrorHandling),
        ("panic!();", Kind::ErrorHandling),
        ("todo!();", Kind::ErrorHandling),
        (
            "unsafe { std::hint::unreachable_unchecked() };",
            Kind::Unsafe,
        ),
        ("drop(77);", Kind::MagicNumber),
        (long.as_str(), Kind::FunctionLength),
        (nested, Kind::NestingDepth),
        (cognitive.as_str(), Kind::Cognitive),
        (cognitive.as_str(), Kind::Cyclomatic),
    ] {
        for (name, code) in of_each_kind(body) {
            let result = analysed_as("src/lib.rs", &code);
            assert_eq!(class_of_f(&result), name, "{code}");
            let found = reported(&result);
            assert!(found.contains(&kind), "{name}, {kind:?}: {found:?}\n{code}");
        }
    }
}

#[test]
fn a_short_function_that_does_little_stays_quiet() {
    for code in [
        "pub fn f() {}",
        "pub fn f(a: usize) -> usize { a }",
        "pub struct S { a: usize } impl S { pub fn f(&self) -> usize { self.a } }",
        "pub struct S { a: usize } pub fn f(a: usize) -> S { S { a } }",
    ] {
        assert!(
            reported(&analysed_as("src/lib.rs", code)).is_empty(),
            "{code}"
        );
    }
}

/// The classification is as it was, and so is the score of IOSP.
#[test]
fn the_function_is_trivial_all_the_same() {
    let [_, _, (_, code)] = of_each_kind("std::fs::read(\"a\").unwrap();");
    let summary = analysed_as("src/lib.rs", &code).summary;
    assert_eq!((summary.trivial, summary.violations), (2, 0));
}

/// A marker is stale if it excuses nothing, and a pin if it is too loose.
#[test]
fn a_marker_works_there_and_is_verified() {
    let marked = |marker: &str, body: &str| {
        let [_, _, (_, code)] = of_each_kind(body);
        let result = analysed_as("src/lib.rs", &format!("// qual:{marker}\n{code}"));
        let stale = result.findings.orphan_suppressions.len();
        (reported(&result).len(), stale)
    };
    let unwrap = "std::fs::read(\"a\").unwrap();";
    let errors = "allow(complexity, error_handling) reason: \"x\"";
    assert_eq!(marked(errors, unwrap), (0, 0));
    assert_eq!(marked(errors, ""), (0, 1));
    let unsafe_block = "unsafe { std::hint::unreachable_unchecked() };";
    assert_eq!(marked("allow(unsafe)", unsafe_block), (0, 0));
    let length =
        |lines: usize| format!("allow(complexity, max_function_lines={lines}) reason: \"x\"");
    let long = LONG.repeat(60);
    assert_eq!(marked(&length(65), &long), (0, 0));
    assert_eq!(marked(&length(200), &long), (0, 1));
}

/// Tests may `unwrap`, but not go on forever.
#[test]
fn a_trivial_test_is_held_to_the_rules_for_tests() {
    let test = |body: &str| format!("#[test]\nfn f() {{\n{body}\n}}");
    let found = |body: &str| {
        let files = [("src/lib.rs", "pub fn g() {}"), ("tests/t.rs", &test(body))];
        reported(&analysed_files(&files))
    };
    assert!(found("std::fs::read(\"a\").unwrap(); drop(77);").is_empty());
    assert_eq!(found(&LONG.repeat(60)), [Kind::FunctionLength]);
}

/// What only a test build has is test code, wherever the attribute stands.
#[test]
fn a_function_for_tests_alone_may_unwrap() {
    for code in [
        "#[cfg(test)] fn f() { read().unwrap(); }",
        "impl S { #[cfg(test)] fn f() { read().unwrap(); } }",
        "trait T { #[cfg(test)] fn f() { read().unwrap(); } }",
        "mod m { #[cfg(test)] trait T { fn f() { read().unwrap(); } } }",
        "mod m { #[cfg(test)] impl S { fn f() { read().unwrap(); } } }",
        "#[cfg(test)] mod t { mod helpers { fn f() { read().unwrap(); } } }",
    ] {
        assert!(
            reported(&analysed_as("src/lib.rs", code)).is_empty(),
            "{code}"
        );
        let code = code.replace("#[cfg(test)]", "#[cfg(unix)]");
        let found = reported(&analysed_as("src/lib.rs", &code));
        assert_eq!(found, [Kind::ErrorHandling], "{code}");
    }
}

/// Below `tests/` a function needs no attribute, nor does one in a test module.
#[test]
fn a_helper_among_tests_may_unwrap() {
    let code = "fn f() { read().unwrap(); } impl S { fn f() { read().unwrap(); } } \
        trait T { fn f() { read().unwrap(); } }";
    let module = format!("#[cfg(test)] mod m {{ {code} }}");
    for (path, code) in [("tests/t.rs", code), ("src/m.rs", &module)] {
        let result = analysed_files(&[("src/lib.rs", "mod m;"), (path, code)]);
        assert!(reported(&result).is_empty(), "{path}");
    }
}

/// A pattern says what it is for on the other side of the arrow.
#[test]
fn numbers_in_patterns_are_not_magic() {
    for body in [
        "match a { 5 => X, 100..=199 => Y, 300.. => Z, _ => W }",
        "if a > 1 && matches!(a, 5) { X } else { match a { 7..=9 => Y, _ => Z } }",
        "if let 7..=9 = a { X } else { Y }",
    ] {
        let code = format!("fn f(a: u16) -> Kind {{ {body} }}");
        assert!(
            reported(&analysed_as("src/lib.rs", &code)).is_empty(),
            "{code}"
        );
    }
    let found = reported(&analysed_as(
        "src/lib.rs",
        "fn f() -> u16 { for i in 0..9 {} X }",
    ));
    assert_eq!(found, [Kind::MagicNumber]);
}

/// It is a statement there, and an expression without the `;`.
#[test]
fn a_panic_counts_with_a_semicolon_behind_it_too() {
    for body in [
        "panic!()",
        "panic!();",
        "todo!();",
        "unimplemented!();",
        "std::unreachable!();",
    ] {
        let found = reported(&analysed_as("src/lib.rs", &format!("fn f() {{ {body} }}")));
        assert_eq!(found, [Kind::ErrorHandling], "{body}");
    }
}

/// A statement only a test build has is test code, too. `unsafe` counts there as well.
#[test]
fn a_statement_for_tests_alone_may_unwrap() {
    for body in [
        "#[cfg(test)] panic!();",
        "#[cfg(test)] let _ = read().unwrap();",
        "#[cfg(test)] let _ = read().expect(\"x\");",
        "#[cfg(test)] todo!();",
        "#[cfg(test)] { read().unwrap(); drop(77); }",
        "#[cfg(test)] fn check() { read().unwrap(); }",
    ] {
        let code = format!("fn f() {{ {body} }}");
        let found = reported(&analysed_as("src/lib.rs", &code));
        assert!(found.is_empty(), "{code}: {found:?}");
        let code = code.replace("cfg(test)", "cfg(not(test))");
        let found = reported(&analysed_as("src/lib.rs", &code));
        assert!(found.contains(&Kind::ErrorHandling), "{code}: {found:?}");
    }
    let code = "fn f() { #[cfg(test)] { unsafe { std::hint::unreachable_unchecked() } } }";
    assert_eq!(reported(&analysed_as("src/lib.rs", code)), [Kind::Unsafe]);
}

/// A part of an expression only a test build has is test code, too.
#[test]
fn a_part_for_tests_alone_may_unwrap() {
    for body in [
        "match a { #[cfg(test)] 2 => { read().unwrap(); } _ => {} }",
        "let _ = [#[cfg(test)] read().unwrap()];",
        "let _ = (#[cfg(test)] read().unwrap(), a);",
        "let _ = S { a, #[cfg(test)] b: read().unwrap() };",
    ] {
        let code = format!("fn f(a: u8) {{ {body} }}");
        let found = reported(&analysed_as("src/lib.rs", &code));
        assert!(found.is_empty(), "{code}: {found:?}");
        let code = code.replace("cfg(test)", "cfg(not(test))");
        let found = reported(&analysed_as("src/lib.rs", &code));
        assert!(found.contains(&Kind::ErrorHandling), "{code}: {found:?}");
    }
}

/// Where a part for tests alone can stand, with `{part}` for what it holds.
const TEST_ONLY_PARTS: [&str; 4] = [
    "#[cfg(test)] {part};",
    "let _ = [#[cfg(test)] {part}];",
    "match a { #[cfg(test)] 2 => {part}, _ => {} }",
    "let _ = S { a, #[cfg(test)] b: {part} };",
];

/// The metrics of `f` in `code`.
fn metrics_of_f(code: &str) -> crate::adapters::analyzers::iosp::ComplexityMetrics {
    let result = analysed_as("src/lib.rs", code);
    let f = result.results.into_iter().find(|fa| fa.name == "f");
    f.and_then(|fa| fa.complexity).expect("metrics of f")
}

/// What stands around a part for tests alone is counted as before.
#[test]
fn a_part_for_tests_alone_leaves_the_rest_counted() {
    for part in TEST_ONLY_PARTS {
        let part = part.replace("{part}", "read().unwrap()");
        let code = format!("fn f(a: u8) {{ read().unwrap(); drop(77); {part} read().unwrap(); }}");
        let m = metrics_of_f(&code);
        assert_eq!(m.unwrap_count, 2, "{code}");
        assert_eq!(m.magic_numbers.len(), 1, "{code}");
    }
}

/// In a part for tests alone `unsafe` and the complexity count, as in any other.
#[test]
fn a_part_for_tests_alone_still_counts_unsafe_and_complexity() {
    let inner = "{ if a > 1 { if a > 2 { unsafe { g() } } } }";
    for part in TEST_ONLY_PARTS {
        let code = format!("fn f(a: u8) {{ {} }}", part.replace("{part}", inner));
        let open = metrics_of_f(&code.replace("cfg(test)", "cfg(not(test))"));
        let test_only = metrics_of_f(&code);
        let measured = |m: &crate::adapters::analyzers::iosp::ComplexityMetrics| {
            let shape = (m.cognitive_complexity, m.cyclomatic_complexity);
            (shape, m.max_nesting, m.unsafe_blocks)
        };
        assert_eq!(measured(&test_only), measured(&open), "{code}");
        assert_eq!(test_only.unsafe_blocks, 1, "{code}");
    }
}

/// Logic and calls in a part for tests alone make no production function a
/// violation of IOSP: production never runs them.
#[test]
fn a_part_for_tests_alone_is_no_logic_of_production() {
    let shape = |part: &str, inside: &str| {
        let code = format!(
            "fn f(a: u8) {{ own(); {} }}\nfn own() {{}}",
            part.replace("{part}", inside)
        );
        let m = metrics_of_f(&code);
        (m.logic_count, m.call_count)
    };
    for part in TEST_ONLY_PARTS {
        let inside = "{ if a > 1 { own() } }";
        assert_eq!(shape(part, inside), shape(part, "{}"), "{part}");
        let open = part.replace("cfg(test)", "cfg(not(test))");
        assert_ne!(shape(&open, inside), shape(&open, "{}"), "{open}");
    }
    let code = "fn f(a: u8) { own(); #[cfg(test)] if a > 1 { own() } }\nfn own() {}";
    assert_eq!(class_of_f(&analysed_as("src/lib.rs", code)), "integration");
}

/// A macro in the place of a type or a pattern runs nothing.
#[test]
fn a_panic_counts_only_where_it_runs() {
    for code in [
        "fn f() { let _: panic!() = A; }",
        "fn f() { let todo!() = A; }",
    ] {
        let found = reported(&analysed_as("src/lib.rs", code));
        assert!(found.is_empty(), "{code}: {found:?}");
    }
}

/// `qual:allow(iosp)` excuses no complexity finding.
#[test]
fn a_marker_for_iosp_leaves_the_complexity_checks_alone() {
    let code =
        "// qual:allow(iosp)\nfn f(a: bool) { if a { f(false) } read().unwrap(); drop(61); }";
    let result = analysed_as("src/lib.rs", code);
    assert_eq!(result.summary.violations, 0);
    assert!(result.findings.orphan_suppressions.is_empty());
    let found = reported(&result);
    assert!(found.contains(&Kind::ErrorHandling), "{found:?}");
    assert!(found.contains(&Kind::MagicNumber), "{found:?}");
}

/// A function for tests alone is a test, and that is no violation of IOSP.
#[test]
fn a_function_for_tests_alone_is_no_violation() {
    let code = |attr: &str| format!("{attr} fn f(a: bool) {{ if a {{ f(false) }} }}");
    let violations = |attr| analysed_as("src/lib.rs", &code(attr)).summary.violations;
    assert_eq!((violations("#[cfg(test)]"), violations("")), (0, 1));
}

/// An empty body is measured, too: comments are lines of the function.
#[test]
fn an_empty_body_is_measured_too() {
    let code = format!("fn f() {{\n{}}}", "// note\n".repeat(61));
    let found = reported(&analysed_as("src/lib.rs", &code));
    assert_eq!(found, [Kind::FunctionLength]);
}
