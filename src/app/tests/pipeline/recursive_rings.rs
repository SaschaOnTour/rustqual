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
