//! What the dot graph draws for a call, read from real code: a call in a
//! module reaches the module's function, a function declared in a body is
//! reached from that body alone, and shadows a namesake outside.

mod common;

/// The edges of the dot graph of `code`, as `caller -> callee` with each
/// node's id and first label line, in the order drawn.
fn edges(code: &str) -> Vec<String> {
    let files = [("src/lib.rs", code), ("rustqual.toml", "")];
    let dot = common::run_over(&files, &["--no-fail", "--format", "dot"]);
    let label = |id: &str| {
        let line = dot
            .lines()
            .find(|l| l.trim_start().starts_with(&format!("\"{id}\" [label=\"")))
            .unwrap_or_default();
        let rest = line.split("[label=\"").nth(1).unwrap_or_default();
        format!("{id}:{}", rest.split("\\n").next().unwrap_or_default())
    };
    dot.lines()
        .filter_map(|l| l.trim().strip_suffix(';')?.split_once(" -> "))
        .map(|(from, to)| {
            let id = |s: &str| s.trim_matches('"').to_string();
            format!("{} -> {}", label(&id(from)), label(&id(to)))
        })
        .collect()
}

#[test]
fn a_call_in_a_module_reaches_the_modules_function() {
    let found = edges("pub mod m { pub fn g() -> u8 { 1 } pub fn run() -> u8 { g() } }\n");
    assert_eq!(found, ["n1:m::run -> n0:m::g"]);
    let ring = edges(
        "pub mod m {\n    pub fn a(x: u8) -> u8 { if x > 1 { b(x - 1) } else { x } }\n    \
         pub fn b(x: u8) -> u8 { if x > 1 { a(x - 1) } else { x } }\n}\n",
    );
    assert_eq!(ring, ["n0:m::a -> n1:m::b", "n1:m::b -> n0:m::a"]);
}

#[test]
fn a_local_function_is_reached_from_its_body_alone() {
    let found = edges(
        "pub fn a() -> u8 { fn local() -> u8 { 1 } local() }\n\
         pub fn b() -> u8 { fn local() -> u8 { 2 } local() }\n",
    );
    assert_eq!(found, ["n0:a -> n2:local", "n1:b -> n3:local"]);
}

#[test]
fn a_local_function_shadows_its_namesake_outside() {
    let found = edges("pub fn g() -> u8 { 1 }\npub fn run() -> u8 { fn g() -> u8 { 2 } g() }\n");
    assert_eq!(found, ["n1:run -> n2:g"]);
}

/// Each call reaches the local function it sees, not a namesake declared in
/// another body of the same outer function (#89 R3-04).
#[test]
fn a_local_function_is_reached_from_where_it_is_seen() {
    let found = edges(
        "pub fn run() -> u8 { fn a() -> u8 { fn leaf() -> u8 { 1 } leaf() }\n\
         fn b() -> u8 { fn leaf() -> u8 { 2 } leaf() } a() + b() }\n",
    );
    assert_eq!(
        found,
        [
            "n0:run -> n1:a",
            "n0:run -> n2:b",
            "n1:a -> n3:leaf",
            "n2:b -> n4:leaf"
        ]
    );
}

/// `Self::g` and `A::g` reach the type of the caller's module, `m::A::g`
/// the type of the module it names; `crate::g` and `super::g` the free
/// function at the root (#89 R3-14).
#[test]
fn a_path_reaches_what_it_names() {
    let two_types = |call: &str| {
        edges(&format!(
            "pub mod m {{ pub struct A; impl A {{ pub fn g() -> u8 {{ 1 }} pub fn run() -> u8 {{ {call} }} }} }}\n\
             pub mod n {{ pub struct A; impl A {{ pub fn g() -> u8 {{ 2 }} }} }}\n"
        ))
    };
    for call in ["Self::g()", "A::g()"] {
        assert_eq!(two_types(call), ["n1:m::A::run -> n0:m::A::g"], "{call}");
    }
    let qualified = edges(
        "pub mod m { pub struct A; impl A { pub fn g() -> u8 { 1 } } }\n\
         pub mod n { pub struct A; impl A { pub fn g() -> u8 { 2 } } }\n\
         pub fn run(x: u8) -> u8 { if x > 0 { m::A::g() } else { x } }\n",
    );
    assert_eq!(qualified, ["n2:run -> n0:m::A::g"]);
    for call in ["crate::g()", "super::g()"] {
        let found = edges(&format!(
            "pub fn g() -> u8 {{ 1 }}\npub mod m {{ pub fn g() -> u8 {{ 2 }} pub fn run() -> u8 {{ {call} }} }}\n"
        ));
        assert_eq!(found, ["n2:m::run -> n0:g"], "{call}");
    }
}

/// A type in front of a name is no module: `Ext::connect()` of a type with
/// no such function reaches no free `connect` (#89 R3-14).
#[test]
fn a_type_path_reaches_no_free_function() {
    let found = edges(
        "pub struct Ext;\npub fn connect() -> u8 { 1 }\n\
         pub fn run() -> u8 { Ext::connect() }\npub fn direct() -> u8 { crate::connect() }\n",
    );
    assert_eq!(found, ["n2:direct -> n0:connect"]);
}

/// A module declared in a body calls its own functions, not the body's.
#[test]
fn a_module_in_a_body_reaches_its_own_functions() {
    let found = edges(
        "pub fn run() -> u8 {\n    fn leaf() -> u8 { 1 }\n\
         mod m { pub fn leaf() -> u8 { 2 } pub fn x() -> u8 { leaf() } }\n    leaf() + m::x()\n}\n",
    );
    assert_eq!(
        found,
        [
            "n0:run -> n1:leaf",
            "n0:run -> n3:m::x",
            "n3:m::x -> n2:m::leaf"
        ]
    );
}
