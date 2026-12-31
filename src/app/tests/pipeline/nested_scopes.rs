//! A function declared in a body is seen in that body alone, and a function
//! in a module is still called through its type: what excuses a call to it,
//! or makes a call to it a recursion, follows where it can be called.

/// The functions of `code` that are IOSP violations, by name.
fn violations(code: &str) -> Vec<String> {
    violations_in(&[("src/lib.rs", code)])
}

use super::violations_in;

const RING: &str = "pub fn a(x: u8) -> u8 { if x > 1 { b(x - 1) } else { x } }\n\
                    pub fn b(x: u8) -> u8 { if x > 1 { a(x - 1) } else { x } }\n";

/// A safe local `b` in some other function excuses no call to the `b` of
/// the ring.
#[test]
fn a_local_function_excuses_no_call_elsewhere() {
    for elsewhere in [
        "pub fn run() { fn b() {} b(); }\n",
        "#[test]\nfn t() { fn b() {} b(); assert_eq!(a(1), 1); }\n",
    ] {
        let found = violations(&format!("{RING}{elsewhere}"));
        assert_eq!(found, ["a", "b"], "{elsewhere}");
    }
}

/// In its own body it does.
#[test]
fn a_local_function_excuses_its_callers_in_scope() {
    let code = "pub fn run(x: u8) -> u8 {\n    fn leaf(y: u8) -> u8 { y + 1 }\n    \
                if x > 1 { leaf(x) } else { x }\n}\n";
    assert_eq!(violations(code), Vec::<String>::new());
}

/// `A::g` inside `mod m` calls `m::A::g`: an operation, so the caller is
/// excused; `A::work` in `A::work` is the recursion the marker names.
#[test]
fn a_method_in_a_module_is_called_through_its_type() {
    for code in [
        "pub mod m { pub struct A; impl A {\n    pub fn g(x: u8) -> u8 { x + 1 }\n    \
         pub fn run(x: u8) -> u8 { if x > 1 { A::g(x) } else { x } }\n} }\n",
        "pub mod m { pub struct A; impl A {\n    // qual:recursive\n    \
         pub fn work(x: u8) -> u8 { if x > 1 { A::work(x - 1) } else { x } }\n} }\n",
    ] {
        assert_eq!(violations(code), Vec::<String>::new(), "{code}");
    }
}

/// A safe `m::A::g` says nothing about the `A::g` of another module, which
/// violates: a call `A::g` is excused only where no namesake violates.
#[test]
fn a_method_of_a_namesake_type_in_another_module_excuses_nothing() {
    let code = format!(
        "{RING}pub mod m {{ pub struct A; impl A {{ pub fn g(x: u8) -> u8 {{ x + 1 }} }} }}\n\
         pub mod n {{ use crate::a; pub struct A; impl A {{\n    \
         pub fn g(x: u8) -> u8 {{ if x > 1 {{ a(x) }} else {{ x }} }}\n    \
         pub fn run(x: u8) -> u8 {{ if x > 1 {{ A::g(x) }} else {{ x }} }}\n}} }}\n"
    );
    let found = violations(&code);
    assert!(found.contains(&"n::A::run".to_string()), "{found:?}");
}

/// Which `Config::load` a call means, the files cannot tell: one of them is
/// safe, so the call is excused, as it always was.
#[test]
fn a_type_named_alike_in_two_files_excuses_as_before() {
    let a = "pub struct Config;\nimpl Config { pub fn load(x: u8) -> u8 { if x > 1 { x } else { 0 } } }\n";
    let b = "pub struct Config;\nimpl Config { pub fn load(x: u8) -> u8 { if x > 1 { Config::load(x - 1) } else { 0 } } }\n";
    let c = "use crate::a::Config;\npub fn run(x: u8) -> u8 { if x > 3 { Config::load(x) } else { 1 } }\n";
    let found = violations_in(&[("src/a.rs", a), ("src/b.rs", b), ("src/c.rs", c)]);
    assert!(!found.contains(&"run".to_string()), "{found:?}");
}

/// A local free function is never called as a method: it hides no
/// `self.tally()`.
#[test]
fn a_local_function_hides_no_method_of_its_name() {
    let code = "pub struct Bag(pub Vec<u8>);\nimpl Bag {\n    \
        pub fn tally(&self) -> usize { if self.0.is_empty() { 0 } else { self.0.len() } }\n    \
        pub fn total(&self, n: u8) -> usize {\n        \
        fn tally(n: u8) -> usize { if n > 1 { tally(n - 1) + 1 } else { 0 } }\n        \
        let _ = tally;\n        if n > 2 { self.tally() } else { 0 }\n    }\n}\n";
    assert!(
        !violations(code).contains(&"Bag::total".to_string()),
        "{:?}",
        violations(code)
    );
}

/// A function declared in a body hides a namesake outside it there: the
/// safe outer one excuses no call to the local one, which violates.
#[test]
fn a_local_function_hides_a_safe_namesake_outside() {
    let code = format!(
        "{RING}pub fn helper() {{}}\npub fn run(x: u8) -> u8 {{\n    \
         fn helper(x: u8) -> u8 {{ if x > 1 {{ a(x) }} else {{ 0 }} }}\n    \
         if x > 1 {{ helper(x) }} else {{ 0 }}\n}}\n"
    );
    let found = violations(&code);
    assert!(found.contains(&"run".to_string()), "{found:?}");
}

/// Whether each function named `name` in `code` is test code.
fn test_code(code: &str, name: &str) -> Vec<bool> {
    let result = super::analysed_as("src/lib.rs", code);
    let named = result.results.iter().filter(|f| f.name == name);
    named.map(|f| f.is_test).collect()
}

/// What only a test build has is test code, a function in the body of a
/// `#[cfg(test)]` `const` or `static` too, wherever that stands, and one in
/// an array length or a discriminant of a test-only type, field or variant.
#[test]
fn a_function_in_a_test_only_initialiser_is_test_code() {
    let h = "{ fn h() -> u8 { Some(1).unwrap() } }";
    for code in [
        format!("#[cfg(test)] const C: () = {h};\n"),
        format!("#[cfg(test)] static C: () = {h};\n"),
        format!("pub fn outer() {{ #[cfg(test)] const C: () = {h}; }}\n"),
        format!("#[cfg(test)] trait T {{ const C: () = {h}; }}\n"),
        format!("pub struct S;\nimpl S {{ #[cfg(test)] const C: () = {h}; }}\n"),
        format!("#[cfg(test)] enum E {{ A = {{ {h}; 1 }} }}\n"),
        format!("pub enum E {{ #[cfg(test)] A = {{ {h}; 1 }} }}\n"),
        format!("#[cfg(test)] struct S([u8; {{ {h}; 1 }}]);\n"),
        format!("pub struct S {{ #[cfg(test)] f: [u8; {{ {h}; 1 }}] }}\n"),
        format!("#[cfg(test)] type A = [u8; {{ {h}; 1 }}];\n"),
    ] {
        assert_eq!(test_code(&code, "h"), [true], "{code}");
    }
    assert_eq!(test_code(&format!("const C: () = {h};\n"), "h"), [false]);
}

/// A marker above the outer function excuses none of the functions inside,
/// the second as little as the first, nor one on the outer function's line:
/// their findings are their own, and the marker is stale.
#[test]
fn a_marker_above_the_outer_function_covers_no_inner_one_wherever_it_stands() {
    let mut config = crate::config::Config::default();
    config.duplicates.enabled = false;
    config.test_quality.enabled = false;
    config.srp.max_parameters = 1;
    let unwrap = "// qual:allow(complexity, error_handling) reason: \"legacy\"\n";
    let magic = "// qual:allow(complexity, magic_numbers) reason: \"legacy\"\n";
    let params = "// qual:allow(srp, max_parameters=2) reason: \"legacy\"\n";
    let inner = "fn inner() { let _ = Some(1).unwrap(); }";
    for code in [
        format!("{unwrap}pub fn outer() {{\nfn other() {{}}\n{inner}\n}}\n"),
        format!("{unwrap}pub fn outer() {{\nfn other() {{}} {inner}\n}}\n"),
        format!("{unwrap}pub fn outer() {{ {inner} }}\n"),
        format!("{unwrap}#[inline]\npub fn outer() {{ {inner} }}\n"),
        format!(
            "{magic}pub fn outer(x: i32) -> i32 {{\nfn a() {{}}\n\
             fn inner(x: i32) -> i32 {{ x + 731 }}\ninner(x)\n}}\n"
        ),
        format!("{params}pub fn outer() {{\nfn before() {{}}\nfn inner(x: u8, y: u8) {{}}\n}}\n"),
    ] {
        let found = super::open_findings(&code, config.clone());
        let about_inner = found.iter().any(|(_, m)| m.contains("inner"));
        let stale = found.iter().any(|(rule, _)| rule == "orphan");
        assert!(about_inner && stale, "{code}: {found:?}");
    }
}

/// What stands beside an inner function, on its line too, is still the outer
/// function's: its marker covers it and is not stale.
#[test]
fn a_marker_above_the_outer_function_still_covers_what_stands_beside_an_inner_one() {
    let mut config = crate::config::Config::default();
    config.test_quality.enabled = false;
    config.duplicates.detect_dead_code = false;
    let own = "// qual:allow(complexity, error_handling) reason: \"legacy\"\n\
               pub fn outer() { fn inner() {} let _ = Some(1).unwrap(); }\n";
    let matches = "pub enum E { A, B, C }\n// qual:allow(dry, repeated_matches) reason: \"x\"\n\
         pub fn a(e: E) -> u8 {\n    fn h() {} match e { E::A => 1, E::B => 0, E::C => 2 }\n}\n\
         pub fn b(e: E) -> u8 { match e { E::A => 2, E::B => 1, E::C => 0 } }\n\
         pub fn c(e: E) -> u8 { match e { E::A => 0, E::B => 2, E::C => 1 } }\n";
    for code in [own, matches] {
        let found = super::open_findings(code, config.clone());
        assert!(found.is_empty(), "{code}: {found:?}");
    }
}

/// A path through modules of files reaches a function by the end of it that
/// names one: `crate::m::g` the free `g`, `crate::m::A::g` the method `A::g`
/// and never a free `g` (#89 R3-14).
#[test]
fn a_path_through_file_modules_is_excused_by_what_it_names() {
    let lib = "mod m;\npub fn run(x: u8) -> u8 { if x > 0 { crate::m::g() } else { 0 } }\n\
               pub fn through_type(x: u8) -> u8 { if x > 0 { crate::m::A::g(x) } else { 0 } }\n";
    let safe = "impl A { pub fn g(x: u8) -> u8 { x } }\n";
    let violating =
        "impl A {\n    pub fn g(x: u8) -> u8 { if x > 1 { Self::h() } else { x } }\n    \
                     pub fn h() -> u8 { if true { A::g(2) } else { 3 } }\n}\n";
    let cases: [(&str, &[&str]); 2] = [(safe, &[]), (violating, &["A::g", "A::h", "through_type"])];
    for (methods, expected) in cases {
        let module = format!("pub fn g() -> u8 {{ 1 }}\npub struct A;\n{methods}");
        let found = violations_in(&[("src/lib.rs", lib), ("src/m.rs", &module)]);
        assert_eq!(found, expected, "{methods}");
    }
}

/// A type in front of a name is never cut off: `Ext::connect` is not the
/// free `connect`, which a safe one of that name cannot excuse.
#[test]
fn a_path_is_not_cut_behind_its_type() {
    let code = "pub struct Ext;\n\
                impl Ext { pub fn connect(x: u8) -> u8 { if x > 1 { Ext::connect(x - 1) } else { x } } }\n\
                pub fn connect() -> u8 { 1 }\n\
                pub fn run(x: u8) -> u8 { if x > 0 { Ext::connect(x) } else { connect() } }\n\
                pub fn through(x: u8) -> u8 { if x > 0 { crate::Ext::connect(x) } else { 0 } }\n";
    assert_eq!(
        violations_in(&[("src/lib.rs", code)]),
        ["Ext::connect", "run", "through"]
    );
}
