//! Which paths are own calls (#89 R3-14 and the reviews after it): the first
//! name of a path is a module of the workspace only where it is one, a type is
//! the workspace's only if it declares it or writes an inherent `impl` for it,
//! and an associated function only if the workspace writes it.

/// The functions of `code` (in `src/lib.rs`) that are IOSP violations, by
/// qualified name.
fn violations(code: &str) -> Vec<String> {
    super::violations_in(&[("src/lib.rs", code)])
}

/// `ra` and `rz` violate, calling each other with logic.
const RING: &str = "pub fn ra(x: u8) -> u8 { if x > 1 { rz(x - 1) } else { x } }\n\
                    pub fn rz(x: u8) -> u8 { if x > 1 { ra(x - 1) } else { x } }\n";

/// A path through a module a `use` takes from outside the workspace is no own
/// call, whatever the workspace calls a module of its own (#89 R3 round 4).
#[test]
fn a_path_through_an_imported_foreign_module_is_no_own_call() {
    let io = "pub mod io { pub fn flush() {} }\n#[derive(Debug)] pub struct Error;\n\
              pub mod util { use std::io;\n\
              pub fn check(ok: bool) -> Result<(), io::Error> {\n\
              if ok { Ok(()) } else { Err(io::Error::new(io::ErrorKind::Other, \"bad\")) } } }\n";
    assert!(violations(io).is_empty(), "{:?}", violations(io));
    let fs = |import: &str| {
        format!(
            "{RING}pub mod fs {{ pub fn read(x: u8) -> u8 {{ if x > 0 {{ crate::ra(x) }} else {{ 0 }} }} }}\n\
             pub mod util {{ {import}\n\
             pub fn load(p: &str) -> usize {{ if p.is_empty() {{ 0 }} else {{ fs::read(p).map_or(0, |v| v.len()) }} }} }}\n"
        )
    };
    assert_eq!(violations(&fs("use std::fs;")), ["fs::read", "ra", "rz"]);
    let own = format!("{RING}pub mod fs {{ pub fn read(x: u8) -> u8 {{ if x > 0 {{ crate::ra(x) }} else {{ 0 }} }} }}\n\
                       pub mod util {{ use crate::fs;\n\
                       pub fn load(x: u8) -> u8 {{ if x > 0 {{ fs::read(x) }} else {{ 0 }} }} }}\n");
    assert_eq!(violations(&own), ["fs::read", "ra", "rz", "util::load"]);
}

/// A `use` in a block hides a function of that name the blocks around it
/// declare, a glob `use` too.
#[test]
fn an_import_in_a_block_hides_a_local_function() {
    for import in ["use crate::other::b;", "use crate::other::*;"] {
        let code = format!(
            "{RING}pub mod other {{ pub fn b(x: u8) -> u8 {{ x + 1 }} }}\n\
             // qual:api\npub fn run(x: u8) -> u8 {{\n\
             fn b(x: u8) -> u8 {{ if x > 0 {{ crate::ra(x) }} else {{ 0 }} }}\n\
             fn c(x: u8) -> u8 {{ {import} if x > 1 {{ b(x) }} else {{ 0 }} }}\n\
             b(x) + c(x) }}\n"
        );
        assert_eq!(violations(&code), ["b", "ra", "run", "rz"], "{import}");
    }
}

/// The functions of a module declared in a body call each other as the
/// functions of any module do.
#[test]
fn a_module_in_a_body_calls_its_own_functions() {
    let code = "// qual:api\npub fn run(x: u8) -> u8 {\n\
                mod m { pub fn leaf(x: u8) -> u8 { x + 1 }\n\
                pub fn y(x: u8) -> u8 { if x > 1 { leaf(x) } else { 0 } } }\n\
                m::y(x) }\n";
    assert!(violations(code).is_empty(), "{:?}", violations(code));
}

/// A type the workspace only implements a trait for is not its own: its
/// associated functions are no own calls (`Vec::new()` beside
/// `impl Ext for Vec<u8>`), with or without a `use`.
#[test]
fn a_foreign_type_with_an_own_impl_is_no_own_type() {
    let code = "pub trait Ext { fn e(&self) -> u8; }\nimpl Ext for Vec<u8> { fn e(&self) -> u8 { 1 } }\n\
                impl Ext for std::sync::Arc<u8> { fn e(&self) -> u8 { 2 } }\n\
                // qual:api\npub fn f(x: u8) -> Vec<u8> { if x > 0 { Vec::with_capacity(4) } else { Vec::new() } }\n\
                // qual:api\npub fn g(x: std::sync::Arc<u8>) -> u8 { if *x > 0 { std::sync::Arc::try_unwrap(x).unwrap_or(0) } else { 0 } }\n";
    assert!(violations(code).is_empty(), "{:?}", violations(code));
}

/// A crate imported by its own name is the workspace: a binary calling its
/// package's library through `use mytool::a` makes own calls (main did too).
#[test]
fn a_call_into_the_workspace_by_crate_name_is_an_own_call() {
    let lib = "pub fn a(x: u32) -> u32 { if x > 1 { b(x - 1) } else { x } }\n\
               pub fn b(x: u32) -> u32 { if x > 1 { a(x - 1) } else { x } }\n";
    let main = "use mytool::a;\nfn main() { let n = std::env::args().count() as u32; if n > 2 { drop(a(n)); } }\n";
    let found = super::violations_in(&[("src/lib.rs", lib), ("src/main.rs", main)]);
    assert_eq!(found, ["a", "b", "main"]);
}

/// A module named like a crate does not make that crate's paths own:
/// what they name is declared nowhere in the workspace.
#[test]
fn a_module_named_like_a_crate_makes_no_path_through_the_crate_own() {
    // Each workspace namesake violates, so no leaf reclassification can
    // excuse a call that wrongly reaches it: the own-call decision shows.
    let code = "pub mod core { pub fn x() {} }\npub mod serde { pub fn y() {} }\n\
                pub fn max(a: u8, b: u8) -> u8 { if a > b { max(b, a) } else { b } }\n\
                pub struct Cell;\nimpl Cell { pub fn new(a: u8) -> u8 { if a > 1 { Cell::new(a - 1) } else { a } } }\n\
                pub enum Error { A }\nimpl Error { pub fn missing(a: u8) -> Option<u8> { if a > 1 { Error::missing(a - 1) } else { None } } }\n\
                // qual:api\npub fn pick(a: u8, b: u8) -> u8 { if a > 3 { return 0; } core::cmp::max(a, b) }\n\
                // qual:api\npub fn make(a: u8) -> core::cell::Cell<u8> { if a > 3 { return core::cell::Cell::new(0); } core::cell::Cell::new(a) }\n\
                // qual:api\npub fn err(a: u8) -> Option<u8> { if a > 3 { return None; } serde::de::Error::missing(a) }\n";
    assert_eq!(violations(code), ["Cell::new", "Error::missing", "max"]);
}

/// A type a macro declares, or an alias an inherent `impl` is written for,
/// is the workspace's: calling its functions is an own call (main did too).
#[test]
fn a_type_the_workspace_implements_inherently_is_its_own() {
    let code = "macro_rules! id_type { ($name:ident) => { pub struct $name(pub u32); }; }\nid_type!(UserId);\n\
                impl UserId { pub fn next(n: u32) -> UserId { if n > 3 { UserId::next(n - 1) } else { UserId(n) } } }\n\
                pub struct Gen<T>(pub T);\npub type Small = Gen<u8>;\n\
                impl Small { pub fn tiny(n: u8) -> Small { if n > 3 { Small::tiny(n - 1) } else { Gen(n) } } }\n\
                // qual:api\npub fn use_id(n: u32) -> u32 { if n > 1 { return 0; } UserId::next(n).0 }\n\
                // qual:api\npub fn use_small(n: u8) -> u8 { if n > 1 { return 0; } Small::tiny(n).0 }\n";
    assert_eq!(
        violations(code),
        ["Small::tiny", "UserId::next", "use_id", "use_small"]
    );
}

/// A path through a module another crate gives (`use serde::de;
/// de::Error::custom`) is that crate's, whatever the workspace calls a module
/// and a type of its own; an item imported from it by name may be the
/// workspace's (a binary importing its package's library), as main had it.
#[test]
fn a_path_through_an_imported_module_of_a_crate_is_no_own_call() {
    let code = "pub mod de { pub fn x() {} }\npub struct Error;\nimpl Error { pub fn custom(s: &str) -> Self { if s.len() > 1 { Error::custom(&s[1..]) } else { Error } } }\n\
                pub mod value { use serde::de;\n\
                // qual:api\npub fn check(ok: bool) -> Result<(), Error> { if ok { Ok(()) } else { Err(de::Error::custom(\"bad\")) } } }\n";
    assert_eq!(violations(code), ["Error::custom"]);
}

/// A module of the package imported by the package's name (a bench saying
/// `use mytool::thread; thread::scope()`) reads like a module of another
/// crate (`use serde::de`): no `.rs` file tells the two apart, so the call
/// counts as foreign, a missed violation rather than an invented one.
#[test]
fn a_module_of_the_package_imported_by_its_name_is_foreign_known_limit() {
    let lib =
        "pub mod thread { pub fn scope(x: u32) -> u32 { if x > 1 { scope(x - 1) } else { x } } }\n";
    let bench = "use mytool::thread;\nfn run() { let n = std::env::args().count() as u32; if n > 2 { drop(thread::scope(n)); } }\n";
    let found = super::violations_in(&[("src/lib.rs", lib), ("benches/b.rs", bench)]);
    assert_eq!(found, ["thread::scope"]);
}

/// A path's first name is a module of the workspace only where it is one:
/// a child module of the module the call stands in, or one a `use` from
/// `crate`/`self`/`super` brings in. In `codecs/png.rs`, `png::…` is the
/// crate `png`, however the workspace names a module of its own, and so is
/// `::png::…` anywhere, and a crate a `use` names.
#[test]
fn a_module_named_like_a_crate_is_the_crate_where_it_is_not_in_scope() {
    let lib = "pub mod codecs;\npub mod crypto;\npub trait Encoder { fn encode(&self) -> u32; }\n\
               pub mod hmac { pub trait Key { fn sign(&self) -> u32; } }\npub mod backend { pub fn x() {} }\n";
    let codecs = "pub mod png;\n\
                  pub fn inner(x: u32) -> u32 { if x > 3 { return 1; } png::helper(x) }\n";
    let png = "pub fn helper(x: u32) -> u32 { if x > 1 { helper(x - 1) } else { x } }\n\
               pub fn encode(x: u32) -> u32 { if x > 3 { return 1; } png::Encoder::with_info(x).0 }\n\
               pub fn colon(x: u32) -> u32 { if x > 3 { return 1; } ::png::Encoder::with_info(x).0 }\n";
    let crypto = "use backend::hmac;\n\
                  pub fn ticket(x: u32) -> u32 { if x > 3 { return 1; } hmac::Key::generate(x).0 }\n\
                  pub fn own(x: u32) -> u32 { if x > 3 { return 1; } crate::codecs::png::helper(x) }\n";
    let found = super::violations_in(&[
        ("src/lib.rs", lib),
        ("src/codecs/mod.rs", codecs),
        ("src/codecs/png.rs", png),
        ("src/crypto.rs", crypto),
    ]);
    assert_eq!(found, ["helper", "inner", "own"]);
}

/// A glob from the workspace (`use super::*`) brings in its sibling modules,
/// and `use dom;` names the module `dom` (the 2015 form; a crate needs no
/// `use` in 2018): calls through either are own calls, a glob from a crate
/// brings in none.
#[test]
fn a_module_a_glob_or_a_lone_use_brings_in_is_the_workspaces() {
    let lib =
        "pub mod dom { pub fn leaf(x: u32) -> u32 { if x > 1 { leaf(x - 1) } else { x } } }\n\
               pub mod caller;\n";
    for (import, own) in [
        ("use super::*;", true),
        ("use crate::*;", true),
        ("use dom;", true),
        ("use html::*;", false),
        ("", false),
    ] {
        let caller = format!(
            "{import}\npub fn run(x: u32) -> u32 {{ if x > 3 {{ return 1; }} dom::leaf(x) }}\n"
        );
        let found = super::violations_in(&[("src/lib.rs", lib), ("src/caller.rs", &caller)]);
        assert_eq!(
            found.contains(&"run".to_string()),
            own,
            "{import}: {found:?}"
        );
    }
}

/// What an import's path starts at is resolved where the import stands, never
/// in a scope nearer the call: two renames pointing at each other end
/// (`use a::y as b;` outside, `use b::x as a;` in the body), and a `mod png`
/// in a body says nothing about the `png` a file's `use png as helpers` means.
#[test]
fn an_import_root_is_resolved_where_the_import_stands() {
    let ring = "mod a { pub mod y { pub mod x { pub fn f(n: u8) -> u8 { if n > 1 { f(n - 1) } else { n } } } } }\n\
                use a::y as b;\n\
                pub fn cycle(n: u8) -> u8 { use b::x as a; if n > 3 { return 0; } a::f(n) }\n";
    assert_eq!(violations(ring), ["a::y::x::f", "cycle"]);
    let shadow = "pub mod helpers { pub fn encode(n: u8) -> u8 { if n > 1 { encode(n - 1) } else { n } } }\n\
                  pub mod other { use png as helpers;\n\
                  // qual:api\npub fn call(n: u8) -> u8 { mod png {} if n > 3 { return 0; } helpers::encode(n) } }\n";
    assert_eq!(violations(shadow), ["helpers::encode"]);
}

/// A glob in a block hides only what it brings in: one from elsewhere
/// (`use Kind::*`, `use std::cmp::Ordering::*`) leaves the file's
/// `use crate::helpers` in force.
#[test]
fn a_glob_from_elsewhere_hides_no_outer_module() {
    let lib = "pub mod helpers { pub fn g(n: u8) -> u8 { if n > 1 { g(n - 1) } else { n } } }\n\
               pub enum Kind { A, B }\npub mod user;\n";
    for glob in ["use Kind::*;", "use std::cmp::Ordering::*;", ""] {
        let user = format!(
            "use crate::helpers;\nuse crate::Kind;\n\
             pub fn run(k: Kind) -> u8 {{ {glob} if matches!(k, Kind::A) {{ return 0; }} helpers::g(1) }}\n"
        );
        let found = super::violations_in(&[("src/lib.rs", lib), ("src/user.rs", &user)]);
        assert!(found.contains(&"run".to_string()), "{glob}: {found:?}");
    }
}

/// A type the workspace declares is no crate, whatever its case
/// (`c32::make()` beside `struct c32`); a primitive is no own type even where
/// a macro attribute writes an `impl f64` (typst's `#[scope]`).
#[test]
fn a_lowercase_type_of_the_workspace_is_no_crate() {
    let code = "#[allow(non_camel_case_types)]\npub struct c32;\n\
                impl c32 { pub fn make(n: u8) -> Self { if n > 1 { c32::make(n - 1) } else { c32 } } }\n\
                // qual:api\npub fn same_file(n: u8) -> u8 { let _ = c32::make(n); if n > 1 { 1 } else { 2 } }\n\
                impl f64 { pub fn from_bytes(n: u8) -> u8 { if n > 1 { return 0; } f64::from_bytes(n - 1) } }\n";
    assert_eq!(violations(code), ["c32::make", "same_file"]);
}

/// `use png::{self, …}` names the crate `png` from 2018 on, unlike a lone
/// `use png;`, which may be the 2015 import of a module; and of two imports
/// of one name under different `cfg`s the order does not decide.
#[test]
fn a_self_import_names_a_crate_and_cfg_twins_do_not_depend_on_order() {
    let lib = "pub mod codecs;\npub mod backend { pub fn encode(n: u8) -> u8 { if n > 1 { encode(n - 1) } else { n } } }\n\
               pub struct Encoder;\nimpl Encoder { pub fn with_info(n: u8) -> u8 { if n > 1 { Encoder::with_info(n - 1) } else { n } } }\n";
    let codecs = "pub mod png;\npub mod twin;\npub mod twin2;\n";
    let png = "use png::{self, Encoder as PngEncoder};\n\
               // qual:api\npub fn self_group(n: u8) -> u8 { if n > 1 { return 0; } png::Encoder::with_info(n) }\n";
    let twin = "#[cfg(not(feature = \"ext\"))]\nuse png as backend;\n#[cfg(feature = \"ext\")]\nuse crate::backend;\n\
                // qual:api\npub fn twin(n: u8) -> u8 { if n > 1 { return 0; } backend::encode(n) }\n";
    let twin2 = "#[cfg(feature = \"ext\")]\nuse crate::backend;\n#[cfg(not(feature = \"ext\"))]\nuse png as backend;\n\
                 // qual:api\npub fn twin2(n: u8) -> u8 { if n > 1 { return 0; } backend::encode(n) }\n";
    let found = super::violations_in(&[
        ("src/lib.rs", lib),
        ("src/codecs/mod.rs", codecs),
        ("src/codecs/png.rs", png),
        ("src/codecs/twin.rs", twin),
        ("src/codecs/twin2.rs", twin2),
    ]);
    assert_eq!(
        found,
        ["Encoder::with_info", "backend::encode", "twin", "twin2"]
    );
}

/// What a derive writes is no function of the workspace: `Config::default()`
/// on a `#[derive(Default)]` struct is no own call, through a module path or
/// not, while a function the workspace writes for the type is.
#[test]
fn an_associated_function_a_derive_writes_is_no_own_call() {
    let code = "pub mod model { #[derive(Default, Clone)] pub struct Config { pub n: u8 }\n\
                impl Config { pub fn make(n: u8) -> Self { if n > 1 { Config::make(n - 1) } else { Config { n } } } } }\n\
                // qual:api\npub fn load(x: bool) -> model::Config { if x { model::Config::default() } else { model::Config { n: 2 } } }\n\
                // qual:api\npub fn bare(x: bool) -> model::Config { use model::Config; if x { Config::default() } else { Config { n: 2 } } }\n\
                // qual:api\npub fn made(x: bool) -> model::Config { if x { crate::model::Config::make(1) } else { model::Config { n: 2 } } }\n\
                pub struct Other;\nimpl Other { pub fn default(x: u8) -> u8 { x } }\n";
    // Beside a written `Other::default`, `Config::default` still answers no
    // analysed function: no call judged here.
    assert_eq!(violations(code), ["made", "model::Config::make"]);
}

/// A name a `use` brings in from the standard library is the standard
/// library's, capitalised too (`Error::new` after `use std::io::Error;`,
/// beside the workspace's own `Error::new`), and a path written with a
/// leading `::` names a crate even where a module of that name is declared.
#[test]
fn a_standard_import_and_a_leading_colon_name_no_own_function() {
    let code = "pub struct Error;\n\
                impl Error { pub fn new(n: u8) -> u8 { if n > 1 { Error::new(n - 1) } else { n } } }\n\
                pub mod dom { pub fn leaf(x: u8) -> u8 { if x > 1 { leaf(x - 1) } else { x } } }\n\
                pub mod util { use std::io::Error;\n\
                // qual:api\npub fn check(ok: bool) -> Result<(), Error> { if ok { Ok(()) } else { Err(Error::new(std::io::ErrorKind::Other, \"bad\")) } } }\n\
                // qual:api\npub fn run(x: u8) -> u8 { if x > 3 { return 0; } ::dom::leaf(x) }\n";
    assert_eq!(violations(code), ["Error::new", "dom::leaf"]);
}

/// A glob in a nearer block hides no method: `l.b()` still reaches the
/// local `L::b`, which is safe, so no `.b()` elsewhere is called.
#[test]
fn a_nearer_glob_hides_no_local_method() {
    let code = "pub struct T;\n\
                impl T { pub fn b(&self, x: u8) -> u8 { if x > 1 { ping(x) } else { x } } }\n\
                pub fn ping(x: u8) -> u8 { if x > 1 { pong(x - 1) } else { x } }\n\
                pub fn pong(x: u8) -> u8 { if x > 1 { ping(x - 1) } else { x } }\n\
                // qual:api\npub fn run(x: u8) -> u8 { struct L; impl L { fn b(&self, x: u8) -> u8 { x + 1 } }\n\
                let l = L; { use std::cmp::*; if x > 1 { l.b(x) } else { max(x, 1) } } }\n";
    assert_eq!(violations(code), ["T::b", "ping", "pong"]);
}

/// Known limits where the module path is taken for the workspace's (a
/// violation rustc would not see), each for want of knowing what another
/// file declares or which crate a name is: a glob from the workspace brings in
/// any module the workspace declares somewhere (`use super::*; log::init()`),
/// a lone `use log;` is taken for the 2015 import of a module, a capitalised
/// name a crate gives (`use anyhow::Error; Error::msg()`) may be the
/// package's own.
#[test]
fn module_paths_taken_for_the_workspaces_known_limit() {
    let lib = "pub mod log { pub fn init(x: u8) -> u8 { if x > 1 { init(x - 1) } else { x } } }\n\
               pub struct Error;\nimpl Error { pub fn msg(x: u8) -> u8 { if x > 1 { Error::msg(x - 1) } else { x } } }\n\
               pub mod a;\n";
    let cases = [
        ("src/a/b.rs", "use super::*;", "log::init(x)"),
        ("src/lone.rs", "use log;", "log::init(x)"),
        ("src/capital.rs", "use anyhow::Error;", "Error::msg(x)"),
    ];
    for (file, head, call) in cases {
        let code = format!("{head}\n// qual:api\npub fn taken(x: u8) -> u8 {{ if x > 3 {{ return 0; }} {call} }}\n");
        let files = [
            ("src/lib.rs", lib),
            ("src/a/mod.rs", "pub mod b;\n"),
            (file, code.as_str()),
        ];
        let found = super::violations_in(&files);
        assert!(
            found.contains(&"taken".to_string()),
            "{head} {call}: {found:?}"
        );
    }
}

/// Building a variant is no call, whatever a method elsewhere is called
/// (`Event::Release(code)` beside a COM-style `fn Release`).
#[test]
fn a_variant_is_no_call_beside_a_method_of_its_name() {
    let code = "pub enum Event { Release(u8), Press(u8) }\npub struct Unknown;\n\
                #[allow(non_snake_case)]\nimpl Unknown { pub fn Release(&self) -> u32 { 0 } }\n\
                // qual:api\npub fn decode(code: u8) -> Event { if code > 3 { Event::Release(code) } else { Event::Press(code) } }\n";
    assert_eq!(violations(code), Vec::<String>::new());
}

/// A path names a function of the module it goes through: `ffi::abs` is no
/// call of the caller `abs` (an `extern` function, a re-export of `std`, or
/// what a macro writes, none analysed), and a call nothing analysed answers
/// is excused, as it calls nothing judged here; so is a prelude `drop(x)`
/// beside a `fn drop` declared in another body.
#[test]
fn a_path_reaches_only_a_function_of_its_module() {
    let lib = "mod ffi { extern \"C\" { pub fn abs(x: i32) -> i32; } }\n\
               // qual:api\npub fn abs(x: i32) -> Option<i32> { let r = unsafe { ffi::abs(x) }; if r < 0 { None } else { Some(r) } }\n\
               pub mod compat { pub use std::cmp::max; }\n\
               // qual:api\npub fn max(a: u8, b: u8) -> u8 { if a > 3 { return 0; } compat::max(a, b) }\n\
               // qual:api\npub fn waker() -> u8 { fn drop(_: u8) {} drop(1); 1 }\n\
               // qual:api\npub fn consume(v: Vec<u8>, n: u8) -> u8 { if n > 3 { drop(v); return 0; } n }\n";
    assert_eq!(violations(lib), Vec::<String>::new());
}

/// A qualified name is matched without its generics (`OT::Context<'a>::new`
/// is `OT::Context::new`), and a type of the caller's own module is the one
/// its bare name means (`Parser::new` inside `mod toml` beside a violating
/// `Parser::new` elsewhere).
#[test]
fn a_qualified_call_finds_generic_types_and_the_callers_module() {
    let code = "#[allow(non_snake_case)]\npub mod OT { pub struct Context<'a> { pub data: &'a [u8] }\n\
                impl<'a> Context<'a> { pub fn new(data: &'a [u8]) -> Self { Context { data } } } }\n\
                // qual:api\npub fn apply(data: &[u8]) -> usize { if data.len() > 10 { return 10; } OT::Context::new(data).data.len() }\n\
                pub mod json { pub struct Parser<'a>(pub &'a str); impl<'a> Parser<'a> { pub fn new(text: &'a str) -> Self { Parser(text) } } }\n\
                pub struct Parser(pub usize);\n\
                impl Parser { pub fn new(depth: usize) -> Self { if depth > 8 { return Parser(8); } Parser::new(depth + 1) } }\n\
                // qual:api\npub fn length(text: &str) -> usize { if text.is_empty() { return 0; } json::Parser::new(text).0.len() }\n\
                pub mod toml { pub struct Parser(pub usize); impl Parser { pub fn new(n: usize) -> Self { Parser(n) } }\n\
                // qual:api\npub fn depth(n: usize) -> usize { if n == 0 { return 0; } Parser::new(n).0 } }\n";
    assert_eq!(violations(code), ["Parser::new"]);
}

/// A method call says nothing of its receiver's module: `.len()` in
/// `Chain::len` is no call of `Chain::len` because the two stand in one
/// module; a safe `.len()` elsewhere excuses it as before.
#[test]
fn a_method_call_prefers_no_function_of_the_callers_module() {
    let code = "pub struct Chain(Vec<u8>);\n\
                impl Chain { pub fn len(&self) -> usize { if self.0.is_empty() { return 0; } self.0.len() } }\n\
                pub mod other { pub struct V; impl V { pub fn len(&self) -> usize { 1 } } }\n";
    assert_eq!(violations(code), Vec::<String>::new());
}

/// `crate::`, `self::` and `super::` say which module a path starts from:
/// `crate::try_cast` in `checked.rs` is the crate root's `try_cast`, not the
/// caller of that name beside it.
#[test]
fn a_path_from_the_crate_root_means_the_roots_function() {
    let lib = "pub mod checked;\npub fn try_cast(x: u8) -> Option<u8> { Some(x) }\n";
    let checked = "// qual:api\npub fn try_cast(x: u8) -> u8 { if x > 3 { return 0; } crate::try_cast(x).unwrap_or(0) }\n\
                   // qual:api\npub fn cast(x: u8) -> u8 { if x > 3 { return 0; } super::try_cast(x).unwrap_or(0) }\n";
    let found = super::violations_in(&[("src/lib.rs", lib), ("src/checked.rs", checked)]);
    assert_eq!(found, Vec::<String>::new());
}
