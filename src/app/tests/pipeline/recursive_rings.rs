//! `qual:recursive` takes away the calls of a recursion: a function's calls
//! to itself, and the calls around a ring of functions that are each marked.

use super::violations_in;

/// `a` → `b` → `c` → `a`, each with logic, `marked` of them marked, and a
/// violating `other` that `a` calls too if `with_other`.
fn ring(marked: &[&str], with_other: bool) -> Vec<String> {
    let marker = |name: &str| match marked.contains(&name) {
        true => "// qual:recursive\n",
        false => "",
    };
    let other = match with_other {
        true => "pub fn other(x: u8) -> u8 { if x > 0 { a(x) } else { 0 } }\n",
        false => "",
    };
    let call_other = if with_other { " + other(x)" } else { "" };
    let code = format!(
        "{}pub fn a(x: u8) -> u8 {{ if x > 1 {{ b(x - 1){call_other} }} else {{ x }} }}\n\
         {}pub fn b(x: u8) -> u8 {{ if x > 1 {{ c(x - 1) }} else {{ x }} }}\n\
         {}pub fn c(x: u8) -> u8 {{ if x > 1 {{ a(x - 1) }} else {{ x }} }}\n{other}",
        marker("a"),
        marker("b"),
        marker("c")
    );
    violations_in(&[("src/lib.rs", &code)])
}

#[test]
fn a_ring_of_marked_functions_is_a_recursion() {
    assert!(ring(&["a", "b", "c"], false).is_empty());
}

/// One link without a marker leaves the ring: its calls are own calls like
/// any other.
#[test]
fn a_ring_with_an_unmarked_link_is_none() {
    assert_eq!(ring(&["a", "b"], false), ["a", "b", "c"]);
}

/// The marker excuses the ring, not a call out of it to something that
/// violates: `a` calls `other`, which calls `a`, and neither is excused.
#[test]
fn a_call_out_of_the_ring_stays_an_own_call() {
    assert_eq!(ring(&["a", "b", "c"], true), ["a", "other"]);
}

/// Two marked functions that call each other only one way are no ring.
#[test]
fn a_marked_function_calling_another_marked_one_is_no_ring() {
    let code = "// qual:recursive\npub fn a(x: u8) -> u8 { if x > 1 { b(x - 1) } else { x } }\n\
                // qual:recursive\npub fn b(x: u8) -> u8 { if x > 1 { c(x) } else { x } }\n\
                pub fn c(x: u8) -> u8 { if x > 1 { b(x) } else { x } }\n";
    assert_eq!(violations_in(&[("src/lib.rs", code)]), ["a", "b", "c"]);
}

/// A ring of marked local functions is a recursion too: the calls are told
/// apart by where the function they reach stands.
#[test]
fn a_ring_of_marked_local_functions_is_a_recursion() {
    let code = "pub fn run(x: u8) -> u8 {\n\
                    // qual:recursive\n    fn even(x: u8) -> bool { if x == 0 { true } else { odd(x - 1) } }\n\
                    // qual:recursive\n    fn odd(x: u8) -> bool { if x == 0 { false } else { even(x - 1) } }\n\
                    u8::from(even(x))\n}\n";
    assert!(violations_in(&[("src/lib.rs", code)]).is_empty());
    let unmarked = code.replacen("// qual:recursive\n", "", 1);
    assert_eq!(violations_in(&[("src/lib.rs", &unmarked)]), ["even", "odd"]);
}

/// A call that may reach the marked function among others is its
/// recursion: `walk` of a marked `cfg` twin reaches both twins, and the
/// unmarked twin does not undo the marker; it stays a violation itself
/// (#89 R8-01).
#[test]
fn a_call_reaching_the_marked_function_among_others_is_a_recursion() {
    let twins = "#[cfg(unix)]\n// qual:recursive\npub fn walk(x:u8)->u8{if x>1{walk(x-1)}else{x}}\n#[cfg(not(unix))]\npub fn walk(x:u8)->u8{if x>1{walk(x-1)}else{x}}\n";
    assert_eq!(violations_in(&[("src/lib.rs", twins)]), ["walk"]);
}

/// Inside a body the same: a local `walk` of a marked `cfg` twin reaches
/// both twins, and is the marked one's recursion.
#[test]
fn a_local_call_reaching_the_marked_function_among_others_is_a_recursion() {
    let twins = "pub fn run(x: u8) -> u8 {\n    #[cfg(unix)]\n    // qual:recursive\n    fn walk(x:u8)->u8{if x>1{walk(x-1)}else{x}}\n    #[cfg(not(unix))]\n    fn walk(x:u8)->u8{if x>1{walk(x-1)}else{x}}\n    walk(x)\n}\n";
    assert_eq!(violations_in(&[("src/lib.rs", twins)]), ["walk"]);
}

/// A ring whose links are all guesses (`A.b()` may be the marked `A::b` or
/// the violating `B::b`, `A.a()` likewise) is a ring: its marked members are
/// not blamed for the candidates beside them (#89 R8 review).
#[test]
fn a_ring_of_guessed_links_is_a_recursion() {
    let guessed = "pub struct A;\npub struct B;\nimpl A{\n// qual:recursive\npub fn a(&self,x:u8)->u8{if x>1{A.b(x-1)}else{x}}\n// qual:recursive\npub fn b(&self,x:u8)->u8{if x>1{A.a(x-1)}else{x}}\n}\nimpl B{pub fn a(&self,x:u8)->u8{if ping(x){1}else{0}} pub fn b(&self,x:u8)->u8{if ping(x){1}else{0}}}\npub fn ping(x:u8)->bool{if x>1{pong(x-1)}else{false}}\npub fn pong(x:u8)->bool{if x>1{ping(x-1)}else{true}}\n";
    assert_eq!(
        violations_in(&[("src/lib.rs", guessed)]),
        ["B::a", "B::b", "ping", "pong"]
    );
}

/// A call that may reach several functions, none of them in a ring, is no
/// recursion: the marker excuses nothing there.
#[test]
fn a_call_reaching_several_outside_the_ring_is_no_recursion() {
    let code = "pub struct A;\npub struct B;\nimpl A{pub fn c(&self,x:u8)->u8{if ping(x){1}else{0}}}\nimpl B{pub fn c(&self,x:u8)->u8{if ping(x){1}else{0}}}\n// qual:recursive\npub fn run(x:u8)->u8{if x>1{A.c(x)}else{x}}\npub fn ping(x:u8)->bool{if x>1{pong(x-1)}else{false}}\npub fn pong(x:u8)->bool{if x>1{ping(x-1)}else{true}}\n";
    assert_eq!(
        violations_in(&[("src/lib.rs", code)]),
        ["A::c", "B::c", "ping", "pong", "run"]
    );
}

/// A ring through a path that names several functions certainly
/// (`G::<u8>::b` reaches the `b` of every `impl` of `G` in the module) is a
/// ring too: the compiler's choice may be the marked one (#89 R9-04).
#[test]
fn a_ring_through_one_of_several_exact_candidates_is_a_recursion() {
    let generic = "pub struct G<T>(T);\nimpl G<u8>{\n// qual:recursive\npub fn a(x:u8)->u8{if x>1{G::<u8>::b(x-1)}else{x}}\n// qual:recursive\npub fn b(x:u8)->u8{if x>1{G::<u8>::a(x-1)}else{x}}\n}\nimpl G<u16>{\npub fn a(x:u8)->u8{if x>1{G::<u8>::b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{G::<u8>::a(x-1)}else{x}}\n}\n";
    assert_eq!(
        violations_in(&[("src/lib.rs", generic)]),
        Vec::<String>::new()
    );
}

/// A ring through a call through a trait (`<S as T>::a`): the call may
/// reach every function of its name, so the marked ring stands, and only
/// the calls out of it stay violations. Taking it for a call that reaches
/// nothing left the way back through the `impl` and blamed it (#89 R10-01).
#[test]
fn a_ring_through_a_call_through_a_trait_is_a_recursion() {
    let side = "pub struct S;impl S{\npub fn a(x:u8)->u8{x}\n}\npub trait T{fn a(x:u8)->u8;}\nimpl T for S{\n// qual:recursive\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\n// qual:recursive\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{bad(x)}}\npub fn bad(x:u8)->u8{if x>1{worse(x-1)}else{x}}\npub fn worse(x:u8)->u8{if x>1{bad(x-1)}else{x}}\n";
    let three = "pub struct S;\npub trait T{fn a(x:u8)->u8;}\nimpl T for S{\n// qual:recursive\nfn a(x:u8)->u8{if x>1{middle(x-1)}else{x}}\n}\n// qual:recursive\npub fn middle(x:u8)->u8{if x>1{run(x-1)}else{x}}\n// qual:recursive\npub fn run(x:u8)->u8{if x>1{(&<S as T>::a)(x-1)}else{bad(x)}}\npub fn bad(x:u8)->u8{if x>1{worse(x-1)}else{x}}\npub fn worse(x:u8)->u8{if x>1{bad(x-1)}else{x}}\n";
    for code in [side, three] {
        assert_eq!(
            violations_in(&[("src/lib.rs", code)]),
            ["bad", "run", "worse"],
            "{code}"
        );
    }
}

/// A call through a trait of any type, a reference, a tuple, an array, a
/// slice, a pointer or a function pointer as well, is a link of the ring:
/// the type needs no reading to name the function (#89 R11-04).
#[test]
fn a_ring_through_a_trait_of_any_type_is_a_recursion() {
    let ring = |ty: &str| {
        format!("pub struct S;\npub trait T{{fn a(x:u8)->u8;}}\nimpl T for {ty}{{\n// qual:recursive\nfn a(x:u8)->u8{{if x>1{{run(x-1)}}else{{x}}}}\n}}\n// qual:recursive\npub fn run(x:u8)->u8{{if x>1{{<{ty} as T>::a(x-1)}}else{{bad(x)}}}}\npub fn bad(x:u8)->u8{{if x>1{{worse(x-1)}}else{{x}}}}\npub fn worse(x:u8)->u8{{if x>1{{bad(x-1)}}else{{x}}}}\n")
    };
    for ty in ["&S", "(S,S)", "[u8;2]", "[u8]", "*const S", "fn(u8)->u8"] {
        assert_eq!(
            violations_in(&[("src/lib.rs", &ring(ty))]),
            ["bad", "run", "worse"],
            "{ty}"
        );
    }
}

/// `bad` and `worse` close a ring of their own that nothing marks.
const UNMARKED: &str = "pub fn bad(x:u8)->u8{if x>1{worse(x-1)}else{x}}\npub fn worse(x:u8)->u8{if x>1{bad(x-1)}else{x}}\n";

/// The way back of a ring through a call through a trait counts only where
/// it is production code outside a closure, as any call does: a link in a
/// `#[cfg(test)]` statement or in a closure closes no ring, and the marked
/// `impl` that calls `run` stays a violation.
#[test]
fn a_link_through_a_trait_in_test_code_or_a_closure_closes_no_ring() {
    let ring = |back: &str| {
        format!("pub struct S;\npub trait T{{fn a(x:u8)->u8;}}\nimpl T for S{{\n// qual:recursive\nfn a(x:u8)->u8{{if x>1{{run(x-1)}}else{{x}}}}\n}}\n// qual:recursive\npub fn run(x:u8)->u8{{{back}\nif x>1{{bad(x-1)}}else{{x}}}}\n{UNMARKED}")
    };
    for back in [
        "#[cfg(test)]\nlet _ = <S as T>::a(x);",
        "let f = |y: u8| <S as T>::a(y);\nlet _ = f;",
    ] {
        let found = violations_in(&[("src/lib.rs", &ring(back))]);
        assert_eq!(found, ["S::a", "bad", "run", "worse"], "{back}");
    }
}

/// A raw name on either side of a ring through a trait (`fn r#a`, `<S as
/// T>::r#a`) is the name `a`: the ring stands.
#[test]
fn a_raw_name_through_a_trait_is_its_name() {
    let ring = |declared: &str, called: &str| {
        format!("pub struct S;\npub trait T{{fn {declared}(x:u8)->u8;}}\nimpl T for S{{\n// qual:recursive\nfn {declared}(x:u8)->u8{{if x>1{{run(x-1)}}else{{x}}}}\n}}\n// qual:recursive\npub fn run(x:u8)->u8{{if x>1{{<S as T>::{called}(x-1)}}else{{bad(x)}}}}\n{UNMARKED}")
    };
    for (declared, called) in [("r#a", "a"), ("a", "r#a")] {
        assert_eq!(
            violations_in(&[("src/lib.rs", &ring(declared, called))]),
            ["bad", "run", "worse"],
            "{declared} called {called}"
        );
    }
}

/// The `impl` a call through a trait reaches may be declared in a body:
/// the marked ring through it stands.
#[test]
fn a_ring_through_a_trait_impl_in_a_body_is_a_recursion() {
    let code = format!("// qual:recursive\npub fn run(x:u8)->u8{{\nstruct S;\ntrait T{{fn a(x:u8)->u8;}}\nimpl T for S{{\n// qual:recursive\nfn a(x:u8)->u8{{if x>1{{crate::run(x-1)}}else{{x}}}}\n}}\nif x>1{{<S as T>::a(x-1)}}else{{bad(x)}}}}\n{UNMARKED}");
    assert_eq!(
        violations_in(&[("src/lib.rs", &code)]),
        ["bad", "run", "worse"]
    );
}

/// `<S>::a` names no trait: it is the call `S::a`, not one that may reach
/// every `a`, so a marked trait method `a` elsewhere closes no ring with it.
#[test]
fn a_qualified_type_without_a_trait_is_no_call_through_a_trait() {
    let code = "pub struct S;\npub struct U;\npub trait T{fn a(x:u8)->u8;}\nimpl S{pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\nimpl T for U{\n// qual:recursive\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\n// qual:recursive\npub fn run(x:u8)->u8{if x>1{<S>::a(x-1)}else{x}}\n";
    let found = violations_in(&[("src/lib.rs", code)]);
    assert_eq!(found, ["S::a", "U::a", "run"]);
}
