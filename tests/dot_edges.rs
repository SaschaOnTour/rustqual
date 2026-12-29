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
