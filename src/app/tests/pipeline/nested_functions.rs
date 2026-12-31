//! A function declared inside another one is a function of its own (#76): it
//! is measured on its own, its findings and markers are its own, and the
//! function around it is measured without it. Calling it is still a call.

use super::{analysed_as, analysed_files};
use crate::adapters::analyzers::iosp::Classification;
use crate::config::Config;

/// Each analysed function by name, with its classification as a word.
fn classes(code: &str) -> Vec<(String, &'static str)> {
    let result = analysed_as("src/lib.rs", code);
    let word = |c: &Classification| match c {
        Classification::Integration => "integration",
        Classification::Operation => "operation",
        Classification::Violation { .. } => "violation",
        Classification::Trivial => "trivial",
    };
    let mut found: Vec<_> = result
        .results
        .iter()
        .map(|f| (f.qualified_name.clone(), word(&f.classification)))
        .collect();
    found.sort();
    found
}

const INNER_MATH: &str =
    "// qual:api\npub fn outer() {\n    fn inner(x: u8) -> u8 { x + 42 }\n    let _ = inner(1);\n}\n";

#[test]
fn a_nested_function_is_measured_on_its_own() {
    let found = classes(INNER_MATH);
    let expected = [
        ("inner".to_string(), "operation"),
        ("outer".to_string(), "integration"),
    ];
    assert_eq!(found, expected);
}

#[test]
fn its_findings_are_its_own() {
    let found = super::open_findings(INNER_MATH, Config::default());
    let magic: Vec<_> = found
        .iter()
        .filter(|(rule, _)| rule.contains("magic"))
        .collect();
    assert_eq!(magic.len(), 1, "{found:?}");
    assert!(magic[0].1.contains("inner"), "{found:?}");
    assert!(
        !found.iter().any(|(rule, _)| rule.contains("iosp")),
        "{found:?}"
    );

    let mut one_param = Config::default();
    one_param.srp.max_parameters = 1;
    let params =
        "// qual:api\npub fn outer() {\n    fn inner(x: u8, y: u8) {}\n    inner(1, 2);\n}\n";
    let found = super::open_findings(params, one_param);
    let of_inner = |(rule, name): &(String, String)| rule.contains("param") && name == "inner";
    assert!(found.iter().any(of_inner), "{found:?}");
}

#[test]
fn a_marker_on_a_nested_function_is_its_own() {
    let code = "// qual:api\npub fn outer() {\n    \
                // qual:allow(complexity, magic_numbers) reason: \"a table\"\n    \
                fn inner(x: u8) -> u8 { x + 42 }\n    let _ = inner(1);\n}\n";
    assert_eq!(super::open_findings(code, Config::default()), []);
}

#[test]
fn methods_of_a_type_declared_in_a_function_are_measured() {
    let code = "// qual:api\npub fn outer() -> u8 {\n    struct H;\n    \
                impl H { fn inner(&self) -> u8 { if true { 1 } else { 2 } } }\n    H.inner()\n}\n";
    let names: Vec<String> = classes(code).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["H::inner", "outer"]);
}

/// BP-009 counts the constructions of one function: one in `outer` and one
/// in a function inside it are no two.
#[test]
fn struct_update_boilerplate_stops_at_a_nested_function() {
    let s = "pub struct S { pub a: u8, pub b: u8, pub c: u8 }\n";
    let apart = "// qual:api\npub fn outer() -> S {\n    \
                 fn inner() -> S { S { a: 1, b: 2, c: 3 } }\n    \
                 let _ = inner();\n    S { a: 4, b: 5, c: 6 }\n}\n";
    let together = "// qual:api\npub fn outer() -> S {\n    \
                    let _ = S { a: 1, b: 2, c: 3 };\n    S { a: 4, b: 5, c: 6 }\n}\n";
    let bp009 = |code: &str| {
        let result = analysed_files(&[("src/lib.rs", &format!("{s}{code}"))]);
        let dry = result.findings.dry.iter();
        dry.filter(|f| f.common.rule_id.ends_with("BP-009")).count()
    };
    assert_eq!(bp009(apart), 0);
    assert_eq!(bp009(together), 1);
}

/// Every function is looked at for BP-009, wherever it is declared: inside
/// another one, in an inline module, as a trait's default method.
#[test]
fn struct_update_boilerplate_is_found_in_every_function() {
    let s = "pub struct S { pub a: u8, pub b: u8, pub c: u8 }\n";
    let twice = "let _ = S { a: 1, b: 2, c: 3 }; S { a: 4, b: 5, c: 6 }";
    for code in [
        format!("// qual:api\npub fn outer() -> S {{\n    fn inner() -> S {{ {twice} }}\n    inner()\n}}\n"),
        format!("pub mod m {{\n    use super::S;\n    // qual:api\n    pub fn inner() -> S {{ {twice} }}\n}}\n"),
        format!("pub trait T {{\n    fn inner(&self) -> S {{ {twice} }}\n}}\n"),
    ] {
        let result = analysed_files(&[("src/lib.rs", &format!("{s}{code}"))]);
        let functions: Vec<_> = result
            .findings
            .dry
            .iter()
            .filter(|f| f.common.rule_id.ends_with("BP-009"))
            .map(|f| f.function().unwrap_or_default().to_string())
            .collect();
        assert_eq!(functions.len(), 1, "{code}");
        assert!(functions[0].ends_with("inner"), "{code}: {functions:?}");
    }
}

/// A module declared in a body is no part of it either.
#[test]
fn a_module_inside_a_function_is_measured_apart() {
    let s = "pub struct S { pub a: u8, pub b: u8, pub c: u8 }\n";
    let code = "// qual:api\npub fn outer() -> u8 {\n    \
                mod m { pub fn inner() -> u8 { if true { 42 } else { 7 } } }\n    m::inner()\n}\n";
    // `outer` keeps no logic of `inner`, and calls it through its module.
    let found = classes(code);
    let expected = [
        ("m::inner".to_string(), "operation"),
        ("outer".to_string(), "integration"),
    ];
    assert_eq!(found, expected);
    let apart = "// qual:api\npub fn outer() -> S {\n    \
                 mod m { pub fn inner() -> super::S { super::S { a: 1, b: 2, c: 3 } } }\n    \
                 let _ = m::inner();\n    S { a: 4, b: 5, c: 6 }\n}\n";
    let result = analysed_files(&[("src/lib.rs", &format!("{s}{apart}"))]);
    let dry = result.findings.dry.iter();
    assert_eq!(
        dry.filter(|f| f.common.rule_id.ends_with("BP-009")).count(),
        0
    );
}

/// A function inside a test is test code: no magic numbers, no unwraps.
#[test]
fn a_function_inside_a_test_is_test_code() {
    let code = "#[test]\nfn t() {\n    fn h() -> u8 { 42 }\n    \
                let _ = Some(h()).unwrap();\n    fn g(x: u8) -> u8 { Some(x + 42).unwrap() }\n    g(1);\n}\n";
    let found = super::open_findings(code, Config::default());
    let production = |(rule, _): &(String, String)| {
        rule.contains("magic") || rule.contains("error_handling") || rule.contains("iosp")
    };
    assert!(!found.iter().any(production), "{found:?}");
}

/// A marker above the outer function is not one for a function inside it,
/// wherever that stands: near the top or further down, its findings are its
/// own, and the marker that excused nothing of the outer one is stale.
#[test]
fn a_marker_above_the_outer_function_does_not_cover_an_inner_one() {
    let allow = "// qual:api\n// qual:allow(complexity, magic_numbers) reason: \"a table\"\n";
    for lets in [
        "",
        "    let a = 1;\n    let b = a;\n    let c = b;\n    let _ = c;\n",
    ] {
        let code = format!(
            "{allow}pub fn outer() -> u32 {{\n{lets}    fn table(y: u32) -> u32 {{ y * 4096 + 65535 }}\n    table(1)\n}}\n"
        );
        let found = super::open_findings(&code, Config::default());
        let magic = found
            .iter()
            .filter(|(rule, m)| rule.contains("magic") && m.contains("table"));
        assert_eq!(magic.count(), 2, "{code}: {found:?}");
        assert!(
            found.iter().any(|(rule, _)| rule == "orphan"),
            "{code}: {found:?}"
        );
    }
}

/// Whether `code` holds more clusters than the one allowed.
fn too_many_clusters(code: &str) -> bool {
    let mut one_cluster = Config::default();
    one_cluster.srp.max_independent_clusters = 1;
    one_cluster.srp.min_cluster_statements = 2;
    let found = super::open_findings(code, one_cluster);
    found.iter().any(|(rule, _)| rule.contains("module"))
}

/// `code` is one cluster: no module-cohesion finding with one allowed.
fn assert_one_cluster(code: &str) {
    assert!(!too_many_clusters(code), "{code}");
}

/// Two methods of one name in two `impl`s are two callers: what each calls
/// is not tied together by the name they share.
#[test]
fn namesakes_in_a_file_do_not_tie_their_helpers() {
    let code = "pub struct A(u32);\npub struct B(u32);\n\
                impl A {\n    pub fn new(x: u32) -> Self {\n        let v = parse_a(x);\n        Self(v)\n    }\n}\n\
                impl B {\n    pub fn new(x: u32) -> Self {\n        let v = render_b(x);\n        Self(v)\n    }\n}\n\
                fn parse_a(y: u32) -> u32 {\n    let k = y + 1;\n    k\n}\n\
                fn render_b(y: u32) -> u32 {\n    let k = y + 2;\n    k\n}\n";
    assert!(too_many_clusters(code));
}

/// What a function inside `top` calls is reached through `top`: the module
/// cohesion check sees `top` and `helper` as one cluster.
#[test]
fn what_an_inner_function_calls_ties_its_outer_one() {
    let code = "// qual:api\npub fn entry(x: u32) -> u32 {\n    let a = top(x);\n    let b = top(a);\n    b\n}\n\
                fn top(x: u32) -> u32 {\n    fn inner(y: u32) -> u32 {\n        let z = helper(y);\n        z\n    }\n    \
                let r = inner(x);\n    r\n}\n\
                fn helper(y: u32) -> u32 {\n    let k = y;\n    k\n}\n";
    assert_one_cluster(code);
}

/// A public function's own calls and those of a function inside it are one
/// row: the cohesion check leaves public functions out, so two rows would
/// leave the two helpers apart.
#[test]
fn a_public_function_and_its_inner_one_tie_their_helpers() {
    let code = "// qual:api\npub fn entry(x: u32) -> u32 {\n    fn inner(y: u32) -> u32 {\n        let z = second(y);\n        z\n    }\n    \
                let a = first(x);\n    let b = inner(a);\n    b\n}\n\
                fn first(y: u32) -> u32 {\n    let k = y + 1;\n    k\n}\n\
                fn second(y: u32) -> u32 {\n    let k = y + 2;\n    k\n}\n";
    assert_one_cluster(code);
}

/// A call that leaf reclassification excuses is still a call: a chain of
/// functions reclassified as operations is one cluster, and `dot` draws
/// its edges.
#[test]
fn an_excused_call_still_ties_its_functions() {
    let shape = |name: &str, next: &str| {
        format!(
            "fn {name}(x: u32) -> u32 {{ let w = Wrap::make(x); let a = w.0 + 1; \
             let b = a * 2; if b > 10 {{ {next}(b) }} else {{ 0 }} }}\n"
        )
    };
    let code = format!(
        "pub struct Wrap<T>(pub T);\nimpl<T> Wrap<T> {{ pub fn make(v: T) -> Self {{ Wrap(v) }} }}\n\
         // qual:api\npub fn entry(x: u32) -> u32 {{ step_a(x) }}\n{}{}\
         fn step_c(x: u32) -> u32 {{ let w = Wrap::make(x); let a = w.0 + 1; let b = a * 2; \
         if b > 30 {{ b }} else {{ 2 }} }}\n",
        shape("step_a", "step_b"),
        shape("step_b", "step_c")
    );
    let mut one_cluster = Config::default();
    one_cluster.srp.max_independent_clusters = 1;
    one_cluster.srp.min_cluster_statements = 2;
    one_cluster.test_quality.enabled = false;
    one_cluster.duplicates.enabled = false;
    let found = super::open_findings(&code, one_cluster);
    let module = |(rule, _): &(String, String)| rule.contains("module");
    assert!(!found.iter().any(module), "{found:?}");
}

/// A function inside another one in an inline module is named with the
/// module, as every function there is.
#[test]
fn an_inner_function_is_named_with_its_module() {
    let code = "pub mod m {\n    // qual:api\n    pub fn a() {\n        fn b() -> u8 { 1 }\n        b();\n    }\n}\n";
    let names: Vec<String> = classes(code).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["m::a", "m::b"]);
}

/// The lines of a function declared in a body are its own: the function
/// around it is as long as what is left, so one long inner function is one
/// LONG_FN, not two over the same lines. What the inner function does not
/// measure, and a line with the outer braces, stays the outer one's.
#[test]
fn a_nested_function_s_lines_are_its_own() {
    let lines = |code: &str| -> Vec<(String, usize)> {
        let result = analysed_as("src/lib.rs", code);
        let mut found: Vec<_> = result
            .results
            .iter()
            .filter_map(|f| {
                Some((
                    f.qualified_name.clone(),
                    f.complexity.as_ref()?.function_lines,
                ))
            })
            .collect();
        found.sort();
        found
    };
    // The lines of the bodies inner functions measure are theirs; the
    // signature, its doc and attributes, a struct, a trait of signatures
    // and an empty module stay the outer function's (17 - 8 - 1 = 8).
    let body = "        let a = x;\n".repeat(5);
    let code = format!(
        "pub fn outer(x: u8) -> u8 {{\n    /// Doc.\n    #[inline]\n    fn inner(x: u8) -> u8 {{\n{body}        a\n    }}\n    \
         struct S;\n    impl S {{ fn s() {{}} }}\n    trait T {{ fn t(&self); }}\n    mod m {{}}\n    inner(x)\n}}\n"
    );
    assert_eq!(
        lines(&code),
        [
            ("S::s".to_string(), 1),
            ("inner".to_string(), 8),
            ("outer".to_string(), 8)
        ]
    );
    let one_line = "pub fn outer(x: u8) -> u8 { fn inner(x: u8) -> u8 { x } inner(x) }\n";
    assert_eq!(
        lines(one_line),
        [("inner".to_string(), 1), ("outer".to_string(), 1)]
    );
}

/// A function in the body of a module-level `const` is no function of the
/// module: a call of its name outside that body never reaches it, so it is
/// no candidate beside the module's namesake.
#[test]
fn a_function_in_a_const_body_is_no_candidate_outside_it() {
    let code = "const _: () = {\n    fn helper(n: u8) -> u8 { if n > 1 { crate::run(n - 1) } else { n } }\n};\n\
                fn helper(n: u8) -> u8 { n }\n\
                pub fn run(n: u8) -> u8 { if n > 1 { helper(n - 1) } else { n } }\n";
    assert!(super::violations_in(&[("src/lib.rs", code)]).is_empty());
}

/// An `impl` declared in a body gives its methods to every caller, not to
/// the body alone: `s.go()` may be the safe `S::go` beside a violating
/// `T::go`, and is excused like any guess with a safe candidate.
#[test]
fn the_methods_of_an_impl_in_a_body_are_candidates_everywhere() {
    for (open, close) in [("pub fn hidden() {", "}"), ("const _: () = {", "};")] {
        let code = format!(
            "pub struct S;\npub struct T(u8);\n{open}\n    impl S {{ pub fn go(&self) -> u8 {{ 1 }} }}\n{close}\n\
             impl T {{ pub fn go(&self) -> u8 {{ if self.0 > 1 {{ ping(self.0) }} else {{ 0 }} }} }}\n\
             pub fn ping(n: u8) -> u8 {{ if n > 0 {{ pong(n - 1) }} else {{ 0 }} }}\n\
             pub fn pong(n: u8) -> u8 {{ if n > 0 {{ ping(n - 1) }} else {{ 0 }} }}\n\
             pub fn caller(s: &S, n: u8) -> u8 {{ if n > 3 {{ s.go() }} else {{ 0 }} }}\n"
        );
        assert_eq!(
            super::violations_in(&[("src/lib.rs", &code)]),
            ["T::go", "ping", "pong"],
            "{open}"
        );
    }
}

/// A type a body declares is not the module's type of that name: a path call
/// of the module's `S::new` is not answered by the local `S::new`, whether
/// the module's comes from an inherent `impl` or a trait's.
#[test]
fn a_local_namesake_type_answers_no_path_call_outside_its_body() {
    for code in ["pub struct S(u8);\n\nimpl S {\n    pub fn new() -> S {\n        S(1)\n    }\n}\n\npub fn ping(n: u8) -> u8 {\n    if n > 0 { pong(n - 1) } else { 0 }\n}\n\npub fn pong(n: u8) -> u8 {\n    if n > 0 { ping(n - 1) } else { 0 }\n}\n\npub fn other(n: u8) -> u8 {\n    struct S(u8);\n    impl S {\n        fn new(n: u8) -> S {\n            if n > 1 { S(ping(n)) } else { S(0) }\n        }\n    }\n    S::new(n).0\n}\n\npub fn caller(n: u8) -> u8 {\n    if n > 3 { S::new().0 } else { 0 }\n}\n", "pub struct S(u8);\n\npub trait Tr {\n    fn make() -> Self;\n}\n\nimpl Tr for S {\n    fn make() -> S {\n        S(1)\n    }\n}\n\npub fn ping(n: u8) -> u8 {\n    if n > 0 { pong(n - 1) } else { 0 }\n}\n\npub fn pong(n: u8) -> u8 {\n    if n > 0 { ping(n - 1) } else { 0 }\n}\n\npub fn other(n: u8) -> u8 {\n    struct S(u8);\n    impl S {\n        fn make(n: u8) -> S {\n            if n > 1 { S(ping(n)) } else { S(0) }\n        }\n    }\n    S::make(n).0\n}\n\npub fn caller(n: u8) -> u8 {\n    if n > 3 { S::make().0 } else { 0 }\n}\n"] {
        let found = super::violations_in(&[("src/lib.rs", code)]);
        assert!(!found.contains(&"caller".to_string()), "{found:?}");
    }
}
