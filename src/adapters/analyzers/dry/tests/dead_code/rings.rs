//! Functions that only call each other (#56): a call counts if something that
//! runs makes it.

use super::*;

/// The names reported as never called, and those only tests call.
fn dead(code: &str) -> (Vec<String>, Vec<String>) {
    let of = |found: &[DeadCodeWarning], kind: DeadCodeKind| {
        let found = found.iter().filter(|w| w.kind == kind);
        let mut names: Vec<String> = found.map(|w| w.qualified_name.clone()).collect();
        names.sort();
        names
    };
    let found = detect_unmarked(code);
    (
        of(&found, DeadCodeKind::Uncalled),
        of(&found, DeadCodeKind::TestOnly),
    )
}

#[test]
fn functions_that_only_call_each_other_are_dead() {
    for (code, expected) in [
        ("fn a() { b(); } fn b() { a(); } fn main() {}", "a b"),
        (
            "fn a() { b(); } fn b() { c(); } fn c() { a(); } fn main() {}",
            "a b c",
        ),
        ("fn a(n: u8) { a(n - 1); } fn main() {}", "a"),
        // It hands on to another type's method, and has no caller itself.
        (
            "struct S(Vec<u8>); impl S { fn len(&self) -> usize { self.0.len() } } fn main() {}",
            "S::len",
        ),
        (
            "struct S; impl S { fn a(&self) { self.b(); } fn b(&self) { self.a(); } } fn main() {}",
            "S::a S::b",
        ),
        // Handed on, in a macro, through an alias.
        (
            "fn a() { run(b); } fn b() { vec![a()]; } fn run(f: fn()) {} fn main() { run(x); }",
            "a b",
        ),
        (
            "use b as c; fn a() { c(); } fn b() { a(); } fn main() {}",
            "a b",
        ),
    ] {
        let expected: Vec<&str> = expected.split(' ').collect();
        assert_eq!(dead(code).0, expected, "{code}");
    }
}

#[test]
fn a_ring_something_enters_is_in_use() {
    for code in [
        "fn a() { b(); } fn b() { a(); } fn main() { a(); }",
        "fn a() { b(); } fn b() { a(); } static F: fn() = a;",
        "fn a() { b(); } fn b() { a(); } thread_local! { static X: u8 = a(); }",
        "use a as start; fn a() { b(); } fn b() { a(); } fn main() { start(); }",
        // By code that runs without being called by name.
        "fn a() { b(); } fn b() { a(); } struct S; impl Drop for S { fn drop(&mut self) { a(); } }",
        "trait T { fn go(&self) { a(); } } fn a() { b(); } fn b() { a(); }",
        "#[allow(dead_code)] fn kept() { a(); } fn a() { b(); } fn b() { a(); }",
        "#[no_mangle] pub extern \"C\" fn kept() { a(); } fn a() { b(); } fn b() { a(); }",
        // By a function only a macro declares.
        "cfg_if! { if #[cfg(unix)] { fn go() { a(); } } } fn a() { b(); } fn b() { a(); }",
        "macro_rules! go { () => { a() } } fn a() { b(); } fn b() { a(); } fn main() { go!(); }",
        // By an attribute.
        "#[derive(Serialize)] struct S { #[serde(default = \"a\")] x: u8 } \
         fn a() -> u8 { b() } fn b() -> u8 { a() }",
        // A call to another function of the same name is none to itself.
        "struct Term; impl Term { pub fn hide(&self) { sys::hide(); } } mod sys { pub fn hide() {} }",
        "fn a() { b(); } fn b() { m::a(); } mod m { pub fn a() {} }",
        "mod m { pub fn a() {} } fn a() { b(); } fn b() { a(); } fn main() { m::a(); }",
    ] {
        assert_eq!(dead(code), (vec![], vec![]), "{code}");
    }
}

#[test]
fn a_ring_only_tests_enter_is_test_only() {
    let code = "fn a() { b(); } fn b() { a(); } fn main() {} \
                #[cfg(test)] mod tests { #[test] fn t() { super::a(); } }";
    assert_eq!(dead(code), (vec![], vec!["a".into(), "b".into()]));
}

#[test]
fn what_a_reported_function_calls_waits_for_its_turn() {
    // `helper` has a caller. Whether that one goes or gets a `qual:api` is the
    // author's decision, and the first answer makes the second question moot.
    assert_eq!(
        dead("fn api() { helper(); } fn helper() {} fn main() {}").0,
        ["api"]
    );
    assert_eq!(
        dead("fn api() { a(); } fn a() { b(); } fn b() { a(); } fn main() {}").0,
        ["api"]
    );
    // The same behind a ring.
    assert_eq!(
        dead("fn a() { b(); helper(); } fn b() { a(); } fn helper() {} fn main() {}").0,
        ["a", "b"]
    );
}

#[test]
fn a_marker_on_one_of_a_ring_keeps_the_others() {
    let code = "fn a() { b(); }\nfn b() { a(); }\nfn main() {}\n";
    assert_eq!(detect_marked(code, &[], &[], &HashSet::new()).len(), 2);
    assert!(detect_marked(code, &[1], &[], &HashSet::new()).is_empty());
    // This one says that tests use it, and none does.
    assert_eq!(detect_marked(code, &[], &[1], &HashSet::new()).len(), 2);
}

#[test]
fn a_trait_method_without_a_body_shares_its_name_too() {
    let code = "pub trait Sink { fn create(&mut self); } \
                pub fn create<S: Sink>(s: &mut S) { with_flags(s); } \
                pub fn with_flags<S: Sink>(s: &mut S) { s.create(); }";
    assert_eq!(dead(code), (vec![], vec![]));
}

#[test]
fn a_wrapper_called_like_the_foreign_function_does_not_call_itself_alive() {
    let code = "mod ffi { extern \"C\" { pub fn close(p: u8); } } \
                pub fn close(p: u8) { unsafe { ffi::close(p) } }";
    assert_eq!(dead(code).0, ["close"]);
}

#[test]
fn a_long_chain_behind_a_ring_takes_no_time() {
    // Two walks per function took ten seconds here.
    let chain = (0..8000).map(|i| format!("fn f{i}() {{ f{}(); }}\n", i + 1));
    let code = format!(
        "fn a() {{ b(); }} fn b() {{ a(); f0(); }} fn f8000() {{}}\n{}",
        chain.collect::<String>()
    );
    let start = std::time::Instant::now();
    assert_eq!(dead(&code).0, ["a", "b"]);
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}

#[test]
fn a_ring_with_a_public_way_in_is_reported_there() {
    // Deleting `step` is no option as long as `walk` may have a caller outside,
    // and a marker on `walk` settles both.
    assert_eq!(
        dead("pub fn walk() { step(); } fn step() { walk(); } fn main() {}").0,
        ["walk"]
    );
    assert_eq!(
        dead("pub fn walk() { step(); } pub(crate) fn step() { walk(); } fn main() {}").0,
        ["walk"]
    );
    // Nor is the second ring the question while the first one leads to it.
    assert_eq!(
        dead(
            "fn a() { b(); c(); } fn b() { a(); } fn c() { d(); } fn d() { c(); e(); } \
             fn e() { e(); } fn main() {}"
        )
        .0,
        ["a", "b"]
    );
    // Two rings that know nothing of each other are two questions.
    assert_eq!(
        dead("pub fn a() { c(); } fn c() { a(); } fn e() { e(); } fn main() {}").0,
        ["a", "e"]
    );
}

#[test]
fn a_ring_is_entered_by_every_kind_of_use() {
    for enters in [
        // As a value, by a function: `main` does not call it.
        "fn main() { let f: fn() = a; }",
        "fn main() { let t = [a]; }",
        // Handed to a macro of another crate.
        "fn main() { criterion_group!(x, a); }",
        // Handed to one of our own, which may only spell the name or run it.
        "macro_rules! table { ($f:path) => { [$f] } } fn main() { table!(a)[0](); }",
        "macro_rules! table { ($f:expr) => { [$f] } } fn main() { table!(&a)[0](); }",
        "macro_rules! table { ($f:expr) => {{ let f = $f; f }} } fn main() { table!(a)(); }",
        "use a as start; macro_rules! table { ($f:path) => { [$f] } } fn main() { table!(start)[0](); }",
        "mod m { pub use super::a as start; } macro_rules! table { ($f:path) => { [$f] } } \
         fn main() { table!(m::start)[0](); }",
        "macro_rules! table { ($f:path) => { [$f] } } macro_rules! go { () => { table!(a)[0]() } } \
         fn main() { go!(); }",
        // As a method, outside of any function.
        "static X: u8 = S.a();",
        "trait T { fn go(&self) { self.a(); } }",
    ] {
        let code = format!("fn a() {{ b(); }} fn b() {{ a(); }} {enters}");
        assert_eq!(dead(&code), (vec![], vec![]), "{code}");
    }
}

#[test]
fn a_use_compiled_for_tests_inside_a_ring_is_no_test_entering_it() {
    let code = "fn a() { b(); #[cfg(test)] b(); } fn b() { a(); #[cfg(test)] a(); } fn main() {}";
    assert_eq!(dead(code), (vec!["a".into(), "b".into()], vec![]));
}

#[test]
fn a_method_for_the_crate_alone_is_no_way_in() {
    let code = "struct S; impl S { pub fn a(&self) { self.b(); } \
                pub(crate) fn b(&self) { self.a(); } } fn main() {}";
    assert_eq!(dead(code).0, ["S::a"]);
}

#[test]
fn the_advice_says_that_there_is_a_caller() {
    let test = "#[cfg(test)] mod tests { #[test] fn t() { super::a(); } }";
    for (code, in_ring) in [
        ("fn a() { a(); }".to_string(), true),
        ("fn a() {}".to_string(), false),
        (format!("fn a() {{ a(); }} {test}"), true),
        (format!("fn a() {{}} {test}"), false),
    ] {
        let found = detect_unmarked(&code);
        assert_eq!(found.len(), 1, "{code}");
        assert_eq!(found[0].suggestion.contains("by itself"), in_ring, "{code}");
    }
}

#[test]
fn a_ring_with_something_that_runs_anyway_is_in_use() {
    // The ring calls it back, so it is not kept out for having no caller.
    for code in [
        "#[allow(dead_code)] fn kept() { a(); } fn a() { kept(); }",
        "#[no_mangle] pub extern \"C\" fn kept() { a(); } fn a() { kept(); }",
        "fn main() { a(); } fn a() { main(); }",
        "struct S; impl Iterator for S { fn next(&mut self) { a(self); } } fn a(s: &mut S) { s.next(); }",
    ] {
        assert_eq!(dead(code), (vec![], vec![]), "{code}");
    }
}

#[test]
fn methods_that_only_call_each_other_by_path_are_dead() {
    for path in ["S", "Self"] {
        let code = format!(
            "struct S; impl S {{ fn a() {{ {path}::b(); }} fn b() {{ {path}::a(); }} }} fn main() {{}}"
        );
        assert_eq!(dead(&code).0, ["S::a", "S::b"], "{code}");
    }
}

#[test]
fn a_test_helper_no_test_reaches_is_dead_in_a_ring_as_well() {
    let detect = |code: &str| detect_marked(code, &[], &[1], &HashSet::new());
    let helpers = |code: &str| {
        let found = detect(code);
        names_of_kind(&found, DeadCodeKind::Uncalled).join(" ")
    };
    let ring = "// qual:test_helper\nfn a() { b(); }\n\n\n\nfn b() { a(); }\nfn main() {}\n";
    assert_eq!(helpers(ring), "a b");
    assert_eq!(helpers("// qual:test_helper\nfn a() { a(); }"), "a");
    // Where a test does, the marker speaks for what the helper calls too.
    let test = "#[cfg(test)] mod tests { #[test] fn t() { super::a(); } }";
    assert!(detect(&format!("{ring}{test}")).is_empty());
}

#[test]
fn only_a_public_function_is_offered_the_marker_for_one() {
    for (file, vis, offered) in [
        ("src/lib.rs", "pub ", true),
        ("src/lib.rs", "", false),
        ("src/main.rs", "pub ", false),
    ] {
        let code = format!("{vis}fn a() {{ a(); }}");
        let syntax = syn::parse_file(&code).expect("parse failed");
        let found = dead_code_warnings(&[(file.to_string(), code, syntax)]);
        let advice = &found[0].suggestion;
        assert_eq!(advice.contains("qual:api"), offered, "{file} {vis}");
    }
}

#[test]
fn a_test_that_hands_a_ring_to_an_own_macro_is_a_test_entering_it() {
    let code = "fn a() { b(); } fn b() { a(); } macro_rules! check { ($f:path) => { $f() } } \
                #[cfg(test)] mod tests { use super::*; #[test] fn t() { check!(a); } }";
    assert_eq!(dead(code), (vec![], vec!["a".into(), "b".into()]));
}

#[test]
fn a_ring_that_hands_itself_to_an_own_macro_is_not_entered_by_that() {
    let table = "macro_rules! table { ($f:path) => { [$f] } }";
    for (ring, expected) in [
        ("fn a() { b(); } fn b() { table!(a); a(); }", "a b"),
        ("fn a() { table!(a); a(); }", "a"),
    ] {
        let found = dead(&format!("{table} {ring} fn main() {{}}")).0;
        assert_eq!(found.join(" "), expected, "{ring}");
    }
}

#[test]
fn a_ring_only_tests_enter_gets_the_marker_offered_only_if_public() {
    let test = "#[cfg(test)] mod tests { #[test] fn t() { super::a(); } }";
    for (file, offered) in [("src/lib.rs", true), ("src/main.rs", false)] {
        let code = format!("pub fn a() {{ a(); }} {test}");
        let syntax = syn::parse_file(&code).expect("parse failed");
        let found = dead_code_warnings(&[(file.to_string(), code, syntax)]);
        let advice = &found[0].suggestion;
        assert_eq!(advice.contains("qual:api"), offered, "{file}");
        assert!(advice.contains("qual:test_helper"), "{file}");
    }
}

#[test]
fn helpers_of_test_code_that_only_call_each_other_are_dead() {
    let module = |body: &str| format!("fn main() {{}} #[cfg(test)] mod t {{ {body} }}");
    for (body, expected) in [
        ("fn first(n: u8) { if n > 0 { first(n - 1) } }", "first"),
        (
            "fn first() { second(); } fn second() { first(); }",
            "first second",
        ),
    ] {
        let expected: Vec<&str> = expected.split(' ').collect();
        assert_eq!(
            dead(&module(body)),
            (expected.iter().map(|s| s.to_string()).collect(), vec![]),
            "{body}"
        );
    }
    // A test entering the ring keeps it, and so does an attribute that may run one.
    for body in [
        "fn first() { second(); } fn second() { first(); } #[test] fn t() { first(); }",
        "fn first() { second(); } fn second() { first(); } #[fixture] fn f() { first(); }",
        "fn first() { second(); } fn second() { first(); } const F: fn() = first;",
    ] {
        assert_eq!(dead(&module(body)), (vec![], vec![]), "{body}");
    }
}
