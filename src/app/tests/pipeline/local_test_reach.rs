//! A function declared in a test runs only if something calls it: what it
//! calls is reached from the test through that call alone (#89 R3-05). Two
//! functions of one name declared in different bodies are two functions
//! (#89 R3-13).

use super::test_reach::untested;

/// `main` calls `target` and `other`; the only test checks `other` and
/// declares `item` beside it.
fn beside_the_test(item: &str, rest: &str) -> String {
    format!(
        "fn target() -> u8 {{ 1 }}\nfn other() -> u8 {{ 2 }}\npub struct S;\n\
         fn main() {{ let _ = target() + other(); }}\n\
         #[test] fn unit() {{ {item} {rest} assert_eq!(other(), 2); }}\n"
    )
}

#[test]
fn an_uncalled_function_in_a_test_tests_nothing() {
    for item in [
        "fn unused() -> u8 { target() }",
        "struct L; impl L { fn unused(&self) -> u8 { target() } }",
        "fn outer() -> u8 { fn inner() -> u8 { target() } 1 }",
    ] {
        let found = untested(&beside_the_test(item, ""));
        assert_eq!(found, ["target"], "{item}");
    }
}

#[test]
fn a_called_function_in_a_test_tests_what_it_calls() {
    for (item, call) in [
        ("fn used() -> u8 { target() }", "let _ = used();"),
        (
            "struct L; impl L { fn used(&self) -> u8 { target() } }",
            "let _ = L.used();",
        ),
        (
            "fn outer() -> u8 { fn inner() -> u8 { target() } inner() }",
            "let _ = outer();",
        ),
    ] {
        let found = untested(&beside_the_test(item, call));
        assert!(found.is_empty(), "{item}: {found:?}");
    }
}

/// `run` and `other` each declare a `leaf`; `tested` names what the test
/// calls.
fn two_leaves(tested: &str) -> String {
    format!(
        "fn run(x: u8) -> u8 {{ fn leaf(x: u8) -> u8 {{ if x > 1 {{ x }} else {{ 0 }} }} leaf(x) }}\n\
         fn other(x: u8) -> u8 {{ fn leaf(x: u8) -> u8 {{ if x > 2 {{ x }} else {{ 1 }} }} leaf(x) }}\n\
         fn main() {{ let _ = run(1) + other(2); }}\n\
         #[test] fn unit() {{ assert_eq!({tested}, 1); }}\n"
    )
}

#[test]
fn a_test_of_one_local_function_tests_no_namesake_in_another_body() {
    let found = untested(&two_leaves("other(1)"));
    assert_eq!(
        found.iter().filter(|f| *f == "leaf").count(),
        1,
        "{found:?}"
    );
    assert!(found.contains(&"run".to_string()), "{found:?}");
    // The untested `leaf` is the one in `run`, on the first line.
    let analysis = super::analysed_as("src/main.rs", &two_leaves("other(1)"));
    let untested_leaf = |f: &&crate::domain::findings::TqFinding| {
        f.kind == crate::domain::findings::TqFindingKind::Untested && f.function_name == "leaf"
    };
    let tq = analysis.findings.test_quality.iter();
    let lines: Vec<usize> = tq.filter(untested_leaf).map(|f| f.common.line).collect();
    assert_eq!(lines, [1]);
    let both = untested(&two_leaves("other(1) + run(1) - 1"));
    assert!(both.is_empty(), "{both:?}");
}

#[test]
fn a_local_function_nobody_calls_is_dead_beside_a_called_namesake() {
    let code = "// qual:api\npub fn run() -> u8 {\n    fn leaf() -> u8 { 1 }\n    2\n}\n\
                // qual:api\npub fn other() -> u8 {\n    fn leaf() -> u8 { 1 }\n    leaf()\n}\n";
    assert_eq!(super::dead_and_stale(code), (1, 0));
}

/// Two functions of one name in one block are variants under different
/// `cfg`s: a call may mean either, so neither is dead.
#[test]
fn variants_of_a_local_function_are_both_called() {
    let code = "// qual:api\npub fn run() -> u8 {\n    #[cfg(feature = \"a\")]\n    fn imp() -> u8 { 1 }\n\
                #[cfg(not(feature = \"a\"))]\n    fn imp() -> u8 { 2 }\n    imp()\n}\n";
    assert_eq!(super::dead_and_stale(code), (0, 0));
}

/// A glob in a nearer block may bring in a namesake of a local function, so
/// a call there may mean either: the outer `leaf` is no dead code.
#[test]
fn a_nearer_glob_may_call_what_a_local_function_hides() {
    let code = "pub mod other { pub fn leaf() -> u8 { 2 } }\n\
                // qual:api\npub fn run() -> u8 { fn leaf() -> u8 { 1 } let a = leaf(); { use crate::other::*; a + leaf() } }\n";
    assert_eq!(super::dead_and_stale(code), (0, 0));
}

/// A method call never means a local function: `S.leaf()` beside a local
/// `fn leaf` calls the method.
#[test]
fn a_method_call_is_no_call_of_a_local_function() {
    let code = "pub struct S;\nimpl S { fn leaf(&self) -> u8 { 2 } }\n\
                // qual:api\npub fn run() -> u8 { fn leaf() -> u8 { 1 } S.leaf() + leaf() }\n";
    assert_eq!(super::dead_and_stale(code), (0, 0));
    let tested = "pub struct S;\nimpl S { pub fn leaf(&self) -> u8 { 2 } }\n\
                  fn main() { S.leaf(); }\n\
                  #[test] fn t() { fn leaf() -> u8 { 1 } assert_eq!(S.leaf(), leaf() + 1); }\n";
    assert_eq!(untested(tested), Vec::<String>::new());
}

/// A module declared in a body sees none of the body's functions: its own
/// `leaf` is the one its functions call.
#[test]
fn a_module_in_a_body_calls_its_own_functions() {
    let code = "// qual:api\npub fn run() -> u8 {\n    fn leaf() -> u8 { 1 }\n\
                mod m { pub fn leaf() -> u8 { 2 } pub fn x() -> u8 { leaf() } }\n    leaf() + m::x()\n}\n";
    assert_eq!(super::dead_and_stale(code), (0, 0));
}

/// A production call through an alias does not make the original a function
/// production calls, so no TQ-003 finding asks for its test (#89 R3-17, a
/// known limit, `book/test-quality.md`).
#[test]
fn a_production_call_through_an_alias_asks_for_no_test_known_limit() {
    let code =
        "fn q() -> u8 { 1 }\nmod m { use super::q as renamed; pub fn r() -> u8 { renamed() } }\n\
                fn main() { m::r(); }\n#[test] fn unrelated() { assert!(true); }\n";
    assert_eq!(untested(code), ["m::r"]);
}

/// A function of a module or an `impl` declared in a body is that body's,
/// as a function the body declares is: of two bodies declaring one each,
/// the one nobody calls is dead and the one no test reaches is untested
/// (R4-04).
#[test]
fn a_local_module_or_impl_is_the_bodys_own() {
    for (item, call) in [
        ("mod inner { pub fn q() -> u8 { 1 } }", "inner::q()"),
        ("struct S; impl S { fn q() -> u8 { 1 } }", "S::q()"),
        (
            "mod m { pub mod n { pub fn q() -> u8 { 1 } } }",
            "m::n::q()",
        ),
    ] {
        let dead = format!(
            "// qual:api\npub fn left() -> u8 {{ {item} {call} }}\n\
             // qual:api\npub fn right() -> u8 {{ {item} 1 }}\n"
        );
        assert_eq!(super::dead_and_stale(&dead), (1, 0), "{item}");
        let tested = format!(
            "pub fn left() -> u8 {{ {item} {call} }}\npub fn right() -> u8 {{ {item} {call} }}\n\
             fn main() {{ let _ = left() + right(); }}\n#[test] fn t() {{ assert_eq!(left(), 1); }}\n"
        );
        let found = untested(&tested);
        assert!(found.contains(&"right".to_string()), "{item}: {found:?}");
        assert_eq!(
            found.iter().filter(|f| f.ends_with('q')).count(),
            1,
            "{item}: {found:?}"
        );
    }
}

/// A function of a module or an `impl` in a body is reached however the
/// code around it calls it: from its own module (`q()`, `self::q()`), its
/// own `impl` (`Self::q()`, `S::q()`) or another item of the body.
#[test]
fn a_local_module_or_impl_function_is_reached_from_inside() {
    for (items, call) in [
        (
            "mod inner { pub fn q()->u8{1} pub fn r()->u8{ q() } }",
            "inner::r()",
        ),
        (
            "mod inner { pub fn q()->u8{1} pub fn r()->u8{ self::q() } }",
            "inner::r()",
        ),
        (
            "mod inner { pub mod n { pub fn q()->u8{1} } pub fn r()->u8{ n::q() } }",
            "inner::r()",
        ),
        (
            "mod inner { pub fn q()->u8{1} } struct S; impl S { fn r()->u8{ inner::q() } }",
            "S::r()",
        ),
        (
            "struct S; impl S { fn q()->u8{1} fn r()->u8{ Self::q() } }",
            "S::r()",
        ),
        (
            "struct S; impl S { fn q()->u8{1} fn r()->u8{ S::q() } }",
            "S::r()",
        ),
    ] {
        let code = format!(
            "pub fn run() -> u8 {{ {items} {call} }}\nfn main() {{ let _ = run(); }}\n\
             #[test] fn t() {{ assert_eq!(run(), 1); }}\n"
        );
        assert_eq!(untested(&code), Vec::<String>::new(), "{items}");
        assert_eq!(super::dead_and_stale(&code), (0, 0), "{items}");
    }
}

/// The key of a body's module or type does not take a path the compiler
/// resolves elsewhere: a `use` nearer that rebinds its head (`use crate::x as
/// inner;`, `use crate::S;`), or a trait `impl` in the body, which an
/// inherent function of the type's outranks.
#[test]
fn a_path_rebound_nearer_is_not_the_bodys_own() {
    for code in [
        "pub mod x { pub fn q() -> u8 { 1 } }\n// qual:api\npub fn run() -> u8 { mod inner { pub fn q() -> u8 { 2 } } let a = inner::q(); let b = { use crate::x as inner; inner::q() }; a + b }\n",
        "pub struct S;\nimpl S { pub fn q() -> u8 { 1 } }\n// qual:api\npub fn run() -> u8 { struct S; impl S { fn q() -> u8 { 2 } } let a = S::q(); let b = { use crate::S; S::q() }; a + b }\n",
        "pub struct S;\nimpl S { pub fn q() -> u8 { 1 } }\npub trait T { fn q() -> u8; }\n// qual:api\npub fn run() -> u8 { impl T for S { fn q() -> u8 { 2 } } S::q() }\n",
    ] {
        assert_eq!(super::dead_and_stale(code), (0, 0), "{code}");
    }
}

/// `Self::` names the type of the `impl` it stands in: an outer `impl`'s
/// `Self::label` does not answer in a nested one, inherent or trait; and an
/// `impl crate::a::S` in a body is no `S::q` of the block, since `S` may be
/// another type there.
#[test]
fn self_and_a_path_type_mean_what_the_compiler_says() {
    for code in [
        "use std::fmt;\n// qual:api\npub fn report() -> String { struct Report; impl Report { fn label() -> &'static str { \"report\" } fn render(&self) -> String { struct Line; impl Line { fn label() -> &'static str { \"line\" } } impl fmt::Display for Line { fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(Self::label()) } } format!(\"{} {}\", Self::label(), Line) } } Report.render() }\n",
        "// qual:api\npub fn f() -> u8 { struct S; impl S { fn q() -> u8 { 1 } fn r() -> u8 { struct U; impl U { fn w() -> u8 { Self::q() } } impl U { fn q() -> u8 { 5 } } U::w() } } S::r() + S::q() }\n",
        "pub struct U;\nimpl U { pub fn q() -> u8 { 2 } }\n// qual:api\npub fn f() -> u8 { struct S; impl S { fn q() -> u8 { 1 } fn r() -> u8 { impl U { fn w() -> u8 { Self::q() } } U::w() } } S::r() + S::q() }\n",
        // `S::<u16>::q` is the outer `impl`'s, not the body's `S<u8>::q`.
        "struct S<T>(T);\nimpl S<u16> { fn q() -> u8 { 2 } }\n// qual:api\npub fn f() -> u8 { impl S<u8> { fn q() -> u8 { 1 } } let _ = (S(0u8).0, S(0u16).0); S::<u8>::q() + S::<u16>::q() }\n",
    ] {
        assert_eq!(super::dead_and_stale(code), (0, 0), "{code}");
    }
    let path_type = "mod a { pub struct S; }\nmod b { pub struct S; impl S { pub fn q() -> u8 { 7 } } }\nuse crate::b::S;\n\
                     // qual:api\npub fn run() -> u8 { impl crate::a::S { fn q() -> u8 { 1 } } let _ = crate::a::S; S::q() }\n";
    let dead = super::analysed_as("src/lib.rs", path_type).findings.dry;
    let names: Vec<String> = dead.iter().map(|f| f.common.message.clone()).collect();
    assert!(!names.iter().any(|m| m.contains("b::S::q")), "{names:?}");
}

/// A type a nearer block declares is another `S`: its `S::q` is not the
/// outer block's (the compiler calls the inner one; reporting the inner
/// one dead is a missed finding, reporting the outer one a false one).
#[test]
fn a_type_a_nearer_block_declares_is_another_type() {
    let code = "// qual:api\npub fn f() -> u8 {\n    struct S;\n    impl S { fn q() -> u8 { 1 } }\n    let b = { struct S; { impl S { fn q() -> u8 { 2 } } } S::q() };\n    b + S::q()\n}\n";
    assert_eq!(super::dead_and_stale(code), (0, 0), "{code}");
}

/// Arguments of the function itself (`leaf::<u8>()`) still call the
/// block's `leaf`, not the outer one: only a type's arguments may name
/// another `impl`. The outer `leaf` stays called from tests only.
#[test]
fn a_turbofish_on_the_function_keeps_it_the_blocks() {
    let code = "pub fn leaf() -> u8 { 1 }\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() { assert_eq!(super::leaf(), 1); }\n}\n// qual:api\npub fn f() -> u8 { fn leaf<T>() -> u8 { 2 } leaf::<u8>() }\n";
    let found = super::analysed_as("src/lib.rs", code).findings.dry;
    let messages: Vec<String> = found.iter().map(|f| f.common.message.clone()).collect();
    let only_tests = messages
        .iter()
        .filter(|m| m.contains("leaf — only called from test code"));
    assert_eq!((only_tests.count(), messages.len()), (1, 1), "{messages:?}");
}
