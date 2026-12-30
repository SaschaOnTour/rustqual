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

/// A call through a trait may reach the default method or the override:
/// where it may reach a marked function of the ring, the ring holds; a
/// second candidate does not undo the marker (#89 R8-01). The default,
/// left unmarked, calls `run`, which is safe once the ring is out.
#[test]
fn a_ring_through_one_of_several_candidates_is_a_recursion() {
    let override_marked = "pub struct S;impl S{\npub fn a(x:u8)->u8{x}\n}\npub trait T{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{9}}\n}\nimpl T for S{\n// qual:recursive\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\n// qual:recursive\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{x}}\n\n";
    let all_marked = "pub struct S;\npub trait T<A>{fn a(x:u8)->u8;}\nimpl T<u8> for S{\n// qual:recursive\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl T<u16> for S{\n// qual:recursive\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\n// qual:recursive\npub fn run(x:u8)->u8{if x>1{<S as T<u8>>::a(x-1)}else{x}}\n";
    for (case, code) in [("override", override_marked), ("all_marked", all_marked)] {
        let found = violations_in(&[("src/lib.rs", code)]);
        assert!(found.is_empty(), "{case}: {found:?}");
    }
}

/// A ring whose every link is a guess (`<S as U>::b` may be the default or
/// the marked override) is a ring; where its marked member still violates
/// on its own (it calls a ring of unmarked functions), the caller is not
/// blamed for it (#89 R8 review).
#[test]
fn a_ring_of_guessed_links_is_a_recursion() {
    let guessed = "pub struct S;\nimpl S{pub fn a(x:u8)->u8{x} pub fn b(x:u8)->u8{x}}\npub trait T{ fn a(x:u8)->u8{ if x>1 {<S as U>::b(x-1)} else {x} } }\npub trait U{ fn b(x:u8)->u8{ if x>1 {<S as T>::a(x-1)} else {x} } }\nimpl T for S{\n// qual:recursive\nfn a(x:u8)->u8{ if x>1 {<S as U>::b(x-1)} else {x} }\n}\nimpl U for S{\n// qual:recursive\nfn b(x:u8)->u8{ if x>1 {<S as T>::a(x-1)} else {x} } }\n";
    assert_eq!(
        violations_in(&[("src/lib.rs", guessed)]),
        Vec::<String>::new()
    );
    let still_bad = "pub struct S;\nimpl S{pub fn a(x:u8)->u8{x} pub fn b(x:u8)->u8{x}}\npub trait T{ fn a(x:u8)->u8{ if x>1 {run(x-1)} else {x} } }\nimpl T for S{\n// qual:recursive\nfn a(x:u8)->u8{ if x>1 { run(x-1) + bad(x) } else { x } }\n}\n// qual:recursive\npub fn run(x:u8)->u8{ if x>1 {<S as T>::a(x-1)} else {x} }\npub fn bad(n:u8)->u8{ if n>0 {worse(n-1)} else {0} }\npub fn worse(n:u8)->u8{ if n>0 {bad(n-1)} else {0} }\n";
    assert_eq!(
        violations_in(&[("src/lib.rs", still_bad)]),
        ["S::a", "bad", "worse"]
    );
}
