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
