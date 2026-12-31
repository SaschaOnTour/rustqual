//! A call that sees a function declared in a body reaches that function and
//! no other; a call nothing local answers reaches what its kind of spelling
//! can (#89 R3-03, R3-04, R3-15). The cases are the external review's.

/// The functions of `code` (in `src/lib.rs`) that are IOSP violations, by
/// qualified name.
fn violations(code: &str) -> Vec<String> {
    super::violations_in(&[("src/lib.rs", code)])
}

/// Two local functions calling each other with logic, beside `beside`.
fn local_ring(beside: &str) -> String {
    format!(
        "pub fn run(x: u8) -> u8 {{\n\
         fn a(x: u8) -> u8 {{ if x > 1 {{ b(x - 1) }} else {{ x }} }}\n\
         fn b(x: u8) -> u8 {{ if x > 1 {{ a(x - 1) }} else {{ x }} }}\n\
         {beside} a(x) }}\n"
    )
}

/// A safe `b` that `a` cannot see excuses nothing: one in a sibling's body,
/// one in a block of its own, a local type's associated `b`.
#[test]
fn a_local_function_out_of_sight_excuses_nothing() {
    for beside in [
        "fn other() { fn b() {} b(); } other();",
        "{ fn b() {} b(); }",
        "struct S; impl S { fn b() {} } S::b();",
        "fn inner() { fn b() {} b(); } inner();",
        "mod c { pub fn b() {} } c::b();",
    ] {
        assert_eq!(violations(&local_ring(beside)), ["a", "b"], "{beside}");
    }
}

/// The local `b` a call sees hides the violating one outside, also in a
/// block of its own, and the call beside the block still reaches that one.
#[test]
fn a_call_reaches_the_local_function_it_sees() {
    let ring = "fn a(x: u8) -> u8 { if x > 1 { b(x - 1) } else { x } }\n\
                fn b(x: u8) -> u8 { if x > 1 { a(x - 1) } else { x } }\n";
    let hidden = format!(
        "{ring}pub fn run(x: u8) -> u8 {{ fn b() {{}} if x > 1 {{ b(); 1 }} else {{ x }} }}"
    );
    assert_eq!(violations(&hidden), ["a", "b"]);
    let beside_the_block = format!(
        "{ring}pub fn run(x: u8) -> u8 {{ {{ fn b() {{}} b(); }} if x > 1 {{ b(x) }} else {{ x }} }}"
    );
    assert_eq!(violations(&beside_the_block), ["a", "b", "run"]);
}

/// A free function is never called as a method, a method never by its bare
/// name: neither excuses a call of the other kind.
#[test]
fn a_function_excuses_calls_of_its_own_kind_only() {
    let methods = "pub struct S;\nimpl S {\n\
                   pub fn b(&self, x: u8) -> u8 { if x > 1 { self.a(x - 1) } else { x } }\n\
                   pub fn a(&self, x: u8) -> u8 { if x > 1 { self.b(x - 1) } else { x } }\n}\n";
    assert_eq!(
        violations(&format!("{methods}pub fn b() {{}}\n")),
        ["S::a", "S::b"]
    );
    let free = "fn a(x: u8) -> u8 { if x > 1 { b(x - 1) } else { x } }\n\
                fn b(x: u8) -> u8 { if x > 1 { a(x - 1) } else { x } }\n";
    assert_eq!(
        violations(&format!(
            "{free}pub struct S;\nimpl S {{ pub fn b() {{}} }}\n"
        )),
        ["a", "b"]
    );
}

/// `qual:recursive` takes away the calls of the function to itself, not a
/// call of a method that shares its name.
#[test]
fn a_recursive_marker_takes_away_self_calls_only() {
    let methods = "pub struct S;\nimpl S {\n\
                   pub fn b(&self, x: u8) -> u8 { if x > 1 { self.a(x - 1) } else { x } }\n\
                   pub fn a(&self, x: u8) -> u8 { if x > 1 { self.b(x - 1) } else { x } }\n}\n";
    let marked = format!(
        "{methods}// qual:recursive\npub fn b(x: u8) -> u8 {{ if x > 1 {{ b(x - 1) }} else {{ S.b(x) }} }}\n"
    );
    assert_eq!(violations(&marked), ["S::a", "S::b", "b"]);
}

/// `Self::work` in a marked method is a call of itself.
#[test]
fn a_recursive_marker_knows_self_calls_through_self() {
    for call in [
        "Self::work(x - 1)",
        "Self::work(self, x - 1)",
        "self.work(x - 1)",
    ] {
        let receiver = if call.contains("self") { "&self, " } else { "" };
        let code = format!(
            "pub struct S;\nimpl S {{\n// qual:recursive\n\
             pub fn work({receiver}x: u8) -> u8 {{ if x > 1 {{ {call} }} else {{ x }} }}\n}}\n"
        );
        assert!(violations(&code).is_empty(), "{call}");
    }
}

/// A method call in a body is matched by its name against the local `impl`s,
/// not by its receiver's type: a safe `L::c` there excuses `self.c()` in a
/// ring of `K`'s methods, a missed violation.
#[test]
fn a_local_method_call_is_matched_by_name_known_limit() {
    let code = "// qual:api\npub fn run(x: u8) -> u8 {\n\
                struct K;\nimpl K { fn b(&self, x: u8) -> u8 { if x > 1 { self.c(x - 1) } else { x } }\n\
                fn c(&self, x: u8) -> u8 { if x > 1 { self.b(x - 1) } else { x } } }\n\
                struct L;\nimpl L { fn c(&self, x: u8) -> u8 { x + 1 } }\n\
                K.b(x) + L.c(x)\n}\n";
    assert_eq!(violations(code), Vec::<String>::new());
}

/// An `extern` function declared in a body hides the module's function of
/// its name: `now()` there calls it, nothing analysed, so it is no call of
/// the caller itself.
#[test]
fn an_extern_function_in_a_body_hides_its_namesake() {
    let code = "// qual:api\npub fn now() -> u64 {\n    extern \"C\" { fn now() -> i64; }\n\
                let t = unsafe { now() };\n    if t < 0 { 0 } else { t as u64 }\n}\n";
    assert_eq!(violations(code), Vec::<String>::new());
}
