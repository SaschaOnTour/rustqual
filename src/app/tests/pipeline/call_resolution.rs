//! What a call names, as the compiler reads it: through imports and
//! aliases, in the module its path names, crate by crate. Each case is a
//! review probe: the violations IOSP reports must follow the calls the code
//! makes, nothing a namesake elsewhere does.

use super::violations_in;

/// (case, files, violations).
type Case = (
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static [&'static str],
);

const CASES: &[Case] = &[
    ("ring_fake", &[("src/lib.rs", "pub mod m{\n// qual:recursive\npub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}}\npub mod n{\npub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\n// qual:recursive\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\n}\n")], &["m::a", "m::b", "n::a", "n::b"]),
    ("notself", &[("src/lib.rs", "pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\npub mod m{\n// qual:recursive\npub fn a(x:u8)->u8{if x>1{crate::a(x-1)}else{x}}\n}\n")], &["a", "b", "m::a"]),
    ("notself_file", &[("src/lib.rs", "pub mod m;\npub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\n"), ("src/m.rs", "// qual:recursive\npub fn a(x:u8)->u8{if x>1{crate::a(x-1)}else{x}}\n")], &["a", "a", "b"]),
    ("crate_ring_hit", &[("src/lib.rs", "pub mod m;\npub fn run(x:u8)->u8{if x>1{m::a(x-1)}else{x}}\n"), ("src/m.rs", "pub fn a(x:u8)->u8{if x>1{crate::run(x-1)}else{x}}\n"), ("src/main.rs", "pub mod m{\npub fn a(x:u8)->u8{x}\n}\nfn main(){}")], &["a", "run"]),
    ("short_ring_hit", &[("src/lib.rs", "pub mod outer{\npub mod inner{\npub fn a(x:u8)->u8{if x>1{super::run(x-1)}else{x}}\n}\npub fn run(x:u8)->u8{if x>1{self::inner::a(x-1)}else{x}}\n}\npub mod inner{\npub fn a(x:u8)->u8{x}\n}\n")], &["outer::inner::a", "outer::run"]),
    ("nested_inline_safe", &[("src/lib.rs", "pub mod outer{\npub mod inner{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{inner::a(x)}else{x}}\n}\npub mod inner{\npub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\n}\n")], &["inner::a", "inner::b"]),
    ("nested_inline_bad", &[("src/lib.rs", "pub mod outer{\npub mod inner{\npub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\n}\npub fn run(x:u8)->u8{if x>1{inner::a(x)}else{x}}\n}\npub mod inner{\npub fn a(x:u8)->u8{x}\n}\n")], &["outer::inner::a", "outer::inner::b", "outer::run"]),
    ("x_safe", &[("src/lib.rs", "pub mod m;pub mod unrelated;\npub fn run(x:u8)->u8{if x>1{m::a(x)}else{x}}\n"), ("src/m.rs", "pub fn a(x:u8)->u8{x}\n"), ("src/unrelated.rs", "pub mod m{\npub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\n}\n")], &["m::a", "m::b"]),
    ("x_bad", &[("src/lib.rs", "pub mod m;pub mod unrelated;\npub fn run(x:u8)->u8{if x>1{m::a(x)}else{x}}\n"), ("src/m.rs", "pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\n"), ("src/unrelated.rs", "pub mod m{\npub fn a(x:u8)->u8{x}\n}\n")], &["a", "b", "run"]),
    ("root_x_safe", &[("src/lib.rs", "pub mod m;\npub fn run(x:u8)->u8{if x>1{m::a(x)}else{x}}\n"), ("src/m.rs", "pub fn a(x:u8)->u8{x}\n"), ("src/main.rs", "pub mod m{\npub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\n}\nfn main(){}")], &["m::a", "m::b"]),
    ("use_ring_hit", &[("src/lib.rs", "pub mod m{\npub fn a(x:u8)->u8{if x>1{crate::run(x-1)}else{x}}\n}\nuse crate::m::a;\npub fn run(x:u8)->u8{if x>1{a(x-1)}else{x}}\npub mod n{\npub fn a(x:u8)->u8{x}\n}\n")], &["m::a", "run"]),
    ("use_bad", &[("src/lib.rs", "pub mod m{\npub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\n}\npub mod n{\npub fn a(x:u8)->u8{x}\n}\nuse crate::m::a;\npub fn run(x:u8)->u8{if x>1{a(x)}else{x}}\n")], &["m::a", "m::b", "run"]),
    ("path_import", &[("src/lib.rs", "pub mod left;pub mod right;\nuse crate::left::S;\npub fn run(x:u8)->u8{if x>1{S::a(x)}else{x}}\n"), ("src/left.rs", "pub struct S;\nimpl S{pub fn a(x:u8)->u8{if x>1{Self::b(x-1)}else{x}}pub fn b(x:u8)->u8{if x>1{Self::a(x-1)}else{x}}}\n"), ("src/right.rs", "pub struct S;impl S{pub fn a(x:u8)->u8{x}}")], &["S::a", "S::b", "run"]),
    ("alias_ring", &[("src/lib.rs", "pub mod m{\npub fn a(x:u8)->u8{if x>1{crate::run(x-1)}else{x}}\n}\nuse crate::m as alias;\npub fn run(x:u8)->u8{if x>1{alias::a(x-1)}else{x}}\n")], &["m::a", "run"]),
    ("direct_alias_ring", &[("src/lib.rs", "pub mod m{\npub fn a(x:u8)->u8{if x>1{crate::run(x-1)}else{x}}\n}\nuse crate::m::a as invoke;\npub fn run(x:u8)->u8{if x>1{invoke(x-1)}else{x}}\n")], &["m::a", "run"]),
    ("type_ring", &[("src/lib.rs", "pub struct S;impl S{pub fn a(x:u8)->u8{if x>1{crate::run(x-1)}else{x}}\n}use S as Alias;\npub fn run(x:u8)->u8{if x>1{Alias::a(x-1)}else{x}}\n")], &["S::a", "run"]),
    ("shadow_ring_hit", &[("src/lib.rs", "pub mod m{\npub fn a(x:u8)->u8{if x>1{crate::run(x-1)}else{x}}\n}\npub fn run(x:u8)->u8{if x>1{m::a(x-1)}else{x}}\npub mod other{\npub struct m;}\n")], &["m::a", "run"]),
    ("shadow_type", &[("src/lib.rs", "pub mod m{\npub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\n}\nmod other{pub struct m;}\npub fn run(x:u8)->u8{if x>1{m::a(x)}else{x}}\n")], &["m::a", "m::b", "run"]),
    ("glob_ring", &[("src/lib.rs", "pub fn run(x:u8)->u8{pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n{use std::cmp::*;if x>1{a(x-1)}else{x}}}")], &["a", "run"]),
    ("local_glob", &[("src/lib.rs", "pub fn run(x:u8)->u8{\npub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\n{use std::cmp::*;if x>1{a(x)}else{x}}}")], &["a", "b", "run"]),
    ("local_path_self", &[("src/lib.rs", "pub fn run(x:u8)->u8{pub mod m{\npub fn a(x:u8)->u8{if x>1{self::b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{self::a(x-1)}else{x}}\n}\nif x>1{m::a(x)}else{x}}")], &["m::a", "m::b", "run"]),
    ("local_rec_bare", &[("src/lib.rs", "pub fn run(x:u8)->u8{mod m{pub fn a(x:u8)->u8{if x>1{a(x-1)}else{x}}}if x>1{m::a(x)}else{x}}")], &["m::a", "run"]),
    ("local_rec_direct", &[("src/lib.rs", "pub fn run(x:u8)->u8{mod m{pub fn a(x:u8)->u8{if x>1{self::a(x-1)}else{x}}}if x>1{m::a(x)}else{x}}")], &["m::a", "run"]),
    ("module_nested_local", &[("src/lib.rs", "pub fn run(x:u8)->u8{pub mod m{\npub mod n{\npub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\n}\n}\nif x>1{m::n::a(x)}else{x}}")], &["m::n::a", "m::n::b", "run"]),
    ("local_mod_impl", &[("src/lib.rs", "pub fn run(x:u8)->u8{pub mod m{\npub struct S;\nimpl S{pub fn a(x:u8)->u8{if x>1{Self::b(x-1)}else{x}}pub fn b(x:u8)->u8{if x>1{Self::a(x-1)}else{x}}}\n}\nif x>1{m::S::a(x)}else{x}}")], &["m::S::a", "m::S::b", "run"]),
    ("ufcs_ring", &[("src/lib.rs", "pub struct S;impl S{pub fn a(x:u8)->u8{if x>1{crate::run(x-1)}else{x}}\n}\npub fn run(x:u8)->u8{if x>1{<S>::a(x-1)}else{x}}\n")], &["S::a", "run"]),
    ("ufcs_ufcs", &[("src/lib.rs", "pub struct S;\nimpl S{pub fn a(x:u8)->u8{if x>1{Self::b(x-1)}else{x}}pub fn b(x:u8)->u8{if x>1{Self::a(x-1)}else{x}}}\npub fn a(x:u8)->u8{x}\npub fn run(x:u8)->u8{if x>1{<S>::a(x)}else{x}}\n")], &["S::a", "S::b", "run"]),
    ("upper_ring", &[("src/lib.rs", "pub mod Inner;\npub fn run(x:u8)->u8{if x>1{Inner::a(x-1)}else{x}}\n"), ("src/Inner.rs", "pub fn a(x:u8)->u8{if x>1{crate::run(x-1)}else{x}}\n")], &["a", "run"]),
    ("paren_ring", &[("src/lib.rs", "pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{(a)(x-1)}else{x}}\n")], &["a", "b"]),
    ("paren_ref", &[("src/lib.rs", "pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\npub fn run(x:u8)->u8{if x>1{(&a)(x)}else{x}}\n")], &["a", "b", "run"]),
    ("cb_collide", &[("src/lib.rs", "pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\npub fn run(x:u8,a:fn(u8)->u8)->u8{if x>1{a(x)}else{x}}")], &["a", "b"]),
    ("closure_collide", &[("src/lib.rs", "pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\npub fn run(x:u8)->u8{let a=|v| v; if x>1{a(x)}else{x}}")], &["a", "b"]),
    ("closure_param", &[("src/lib.rs", "pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\npub fn run(x:u8)->u8{let f=|a: fn(u8)->u8| if x>1{a(x)}else{x}; f(b)}")], &["a", "b"]),
    ("shadow_later", &[("src/lib.rs", "pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\npub fn run(x:u8)->u8{let y = if x>1{a(x)}else{x}; let a=|v| v; a(y)}")], &["a", "b", "run"]),
    ("for_value", &[("src/lib.rs", "pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\npub fn run(x:u8, hs:&[fn(u8)->u8])->u8{let mut y=x; for a in hs{if y>1{y=a(y)}} y}")], &["a", "b"]),
    ("arm_value", &[("src/lib.rs", "pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\npub fn run(x:u8, h:Option<fn(u8)->u8>)->u8{match h{Some(a) if x>1 => a(x), _ => x}}")], &["a", "b"]),
    ("if_let_value", &[("src/lib.rs", "pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\npub fn run(x:u8, h:Option<fn(u8)->u8>)->u8{if let Some(a)=h{if x>1{a(x)}else{x}}else{x}}")], &["a", "b"]),
    ("upper_module_elsewhere", &[("src/lib.rs", "pub mod inner{pub mod Config{pub fn unrelated(){}}}\npub struct Config;\nimpl From<u8> for Config{fn from(_:u8)->Self{Config}}\npub fn from(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{from(x-1)}else{x}}\npub fn run(x:u8)->u8{if x>1{let _c=Config::from(x);} x}")], &["b", "from"]),
    ("rec_cfg_twins", &[("src/lib.rs", "// qual:recursive\n#[cfg(unix)]\npub fn walk(x:u8)->u8{if x>1{walk(x-1)}else{x}}\n#[cfg(not(unix))]\npub fn walk(x:u8)->u8{x}\n")], &[]),
    ("rec_cfg_twin_methods", &[("src/lib.rs", "pub struct S;\nimpl S{\n// qual:recursive\n#[cfg(unix)]\npub fn f(x:u8)->u8{if x>1{Self::f(x-1)}else{x}}\n#[cfg(not(unix))]\npub fn f(x:u8)->u8{x}\n}\n")], &[]),
    ("rec_cfg_twin_modules", &[("src/lib.rs", "#[cfg(unix)]\npub mod imp{\n// qual:recursive\npub fn f(x:u8)->u8{if x>1{f(x-1)}else{x}}\n}\n#[cfg(not(unix))]\npub mod imp{pub fn f(x:u8)->u8{x}}\n")], &[]),
    ("rec_turbofish", &[("src/lib.rs", "pub struct G<T>(T);\nimpl G<u8>{\n// qual:recursive\npub fn f(x:u8)->u8{if x>1{G::<u8>::f(x-1)}else{x}}\n}\nimpl G<u16>{pub fn f(x:u8)->u8{x}}\n")], &[]),
    ("rec_reexport", &[("src/lib.rs", "pub use m::S;\npub mod m{pub struct S;\nimpl S{\n// qual:recursive\npub fn f(x:u8)->u8{if x>1{crate::S::f(x-1)}else{x}}\n}}\npub mod n{pub struct S; impl S{pub fn f(x:u8)->u8{x}}}\n")], &[]),
    ("self_through_import", &[("src/lib.rs", "pub mod p{pub struct S; impl S{pub fn new(x:u8)->u8{x}}}\npub mod q{pub struct S; impl S{pub fn new(x:u8)->u8{if x>1{b(x-1)}else{x}}}\npub fn b(x:u8)->u8{if x>1{S::new(x-1)}else{x}}}\npub trait Tr{fn run(x:u8)->u8;}\nuse p::S;\nimpl Tr for S{fn run(x:u8)->u8{if x>1{Self::new(x)}else{x}}}\n")], &["q::S::new", "q::b"]),
    ("test_statement_path", &[("src/lib.rs", "pub mod fast{pub fn a(x:u8)->u8{x}}\npub mod slow{pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}} pub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}}\nuse crate::fast::a;\npub fn run(x:u8)->u8{#[cfg(test)] let _p = { use crate::slow::a; a(x) }; if x>0{a(x)}else{0}}\n")], &["slow::a", "slow::b"]),
    ("inner_glob", &[("src/lib.rs", "pub mod m{pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}} pub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}}\npub mod n{pub fn a(x:u8)->u8{x}}\nuse crate::m::a;\npub fn run(x:u8)->u8{let y = { use crate::n::*; a(x) }; if y>1{y}else{x}}\n")], &["m::a", "m::b"]),
    ("if_let_else", &[("src/lib.rs", "pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\npub fn run(x:u8, h:Option<fn(u8)->u8>)->u8{if let Some(a)=h{a(x)}else{a(x)}}")], &["a", "b", "run"]),
    ("generic_impls", &[("src/lib.rs", "pub struct G<T>(T);\nimpl G<u8>{pub fn mk(x:u8)->u8{if x>1{c(x-1)}else{x}}}\nimpl G<u16>{pub fn mk(x:u8)->u8{x}}\npub fn c(x:u8)->u8{if x>1{d(x-1)}else{x}}\npub fn d(x:u8)->u8{if x>1{c(x-1)}else{x}}\npub fn run(x:u8)->u8{if x>1{G::<u16>::mk(x)}else{x}}\n")], &["G<u8>::mk", "c", "d"]),
    ("generic_ring", &[("src/lib.rs", "pub struct G<T>(pub T);\nimpl G<u8>{pub fn mk(x:u32)->u32{if x>0{G::<u8>::other(x-1)}else{0}} pub fn other(x:u32)->u32{if x>0{G::<u8>::mk(x-1)}else{0}}}\nimpl G<u16>{pub fn mk(x:u32)->u32{x+1}}\npub fn run(x:u32)->u32{if x>1{G::<u16>::mk(x)}else{0}}\n")], &["G<u8>::mk", "G<u8>::other"]),
    ("self_of_an_imported_type", &[("src/lib.rs", "pub mod model;\npub mod ops;\npub mod other;\n"), ("src/model.rs", "pub struct S;\n"), ("src/ops.rs", "use crate::model::S;\nimpl S {\n    pub fn x(v: u8) -> u8 { if v > 1 { crate::other::bad(v) } else { 0 } }\n    pub fn run(v: u8) -> u8 { if v > 1 { Self::x(v) } else { 0 } }\n}\n"), ("src/other.rs", "pub struct S;\nimpl S { pub fn x(v: u8) -> u8 { v + 1 } }\npub fn bad(x: u8) -> u8 { if x > 9 { crate::other::bad(x - 1) } else { x } }\n")], &["S::run", "S::x", "bad"]),
    ("imported_generic", &[("src/lib.rs", "pub mod model;\npub mod ops;\npub mod other;\n"), ("src/model.rs", "pub struct G<T>(pub T);\nimpl G<u8> { pub fn mk(x: u8) -> u8 { if x > 2 { crate::other::bad(x) } else { 0 } } }\nimpl G<u16> { pub fn mk(x: u8) -> u8 { x + 1 } }\n"), ("src/ops.rs", "use crate::model::G;\npub fn a(x: u8) -> u8 { if x > 1 { G::<u16>::mk(x) } else { 0 } }\npub fn b(x: u8) -> u8 { if x > 1 { G::<u8>::mk(x) } else { 0 } }\n"), ("src/other.rs", "pub fn bad(x: u8) -> u8 { if x > 9 { crate::other::bad(x - 1) } else { x } }\n")], &["G<u8>::mk", "b", "bad"]),
    ("test_only_value", &[("src/lib.rs", "pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\npub fn run(x:u8)->u8{#[cfg(test)] let a = |v: u8| v; if x>1{a(x)}else{x}}\n")], &["a", "b", "run"]),
    ("test_only_use", &[("src/lib.rs", "pub mod fast { pub fn a(x: u8) -> u8 { x } }\npub mod slow { pub fn a(x: u8) -> u8 { if x > 1 { b(x - 1) } else { x } }\n pub fn b(x: u8) -> u8 { if x > 1 { a(x - 1) } else { x } } }\n#[cfg(test)]\nuse crate::slow::a;\n#[cfg(not(test))]\nuse crate::fast::a;\npub fn run(x: u8) -> u8 { if x > 1 { a(x) } else { x } }\n")], &["slow::a", "slow::b"]),
    ("test_only_use_in_body", &[("src/lib.rs", "pub mod fast { pub fn a(x: u8) -> u8 { x } }\npub mod slow { pub fn a(x: u8) -> u8 { if x > 1 { b(x - 1) } else { x } }\n pub fn b(x: u8) -> u8 { if x > 1 { a(x - 1) } else { x } } }\nuse crate::fast::a;\npub fn run(x: u8) -> u8 { #[cfg(test)] use crate::slow::a; if x > 1 { a(x) } else { x } }\n")], &["slow::a", "slow::b"]),
    ("self_of_a_trait_default", &[("src/lib.rs", "pub mod ops;\npub mod other;\npub trait Tr { fn x(v: u8) -> u8 { v + 1 } }\n"), ("src/ops.rs", "use crate::Tr;\npub struct S;\nimpl Tr for S {}\nimpl S { pub fn run(v: u8) -> u8 { if v > 1 { Self::x(v) } else { 0 } } }\n"), ("src/other.rs", "pub struct S;\nimpl S { pub fn x(v: u8) -> u8 { if v > 1 { bad(v) } else { 0 } } }\npub fn bad(x: u8) -> u8 { if x > 9 { bad(x - 1) } else { x } }\n")], &["S::x", "bad"]),
    ("raw_ring", &[("src/lib.rs", "pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{r#a(x-1)}else{x}}\n")], &["a", "b"]),
    ("file_safe", &[("src/lib.rs", "pub mod m;\npub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\npub fn run(x:u8)->u8{if x>1{m::a(x)}else{x}}\n"), ("src/m.rs", "pub fn a(x:u8)->u8{x}\n")], &["a", "b"]),
    ("file_bad", &[("src/lib.rs", "pub mod m;\npub fn a(x:u8)->u8{x}\npub fn run(x:u8)->u8{if x>1{m::a(x)}else{x}}\n"), ("src/m.rs", "pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\n")], &["a", "b", "run"]),
    ("super_safe", &[("src/lib.rs", "pub fn a(x:u8)->u8{x}\npub mod inner;\n"), ("src/inner.rs", "pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\npub fn run(x:u8)->u8{if x>1{super::a(x)}else{x}}\n")], &["a", "b"]),
    ("crate_safe", &[("src/lib.rs", "pub fn a(x:u8)->u8{x}\npub mod inner;\n"), ("src/inner.rs", "pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\npub fn run(x:u8)->u8{if x>1{crate::a(x)}else{x}}\n")], &["a", "b"]),
    ("same_safe", &[("src/lib.rs", "pub mod m;\npub mod n;\npub fn run(x:u8)->u8{if x>1{m::a(x)}else{x}}\n"), ("src/m.rs", "pub fn a(x:u8)->u8{x}\n"), ("src/n.rs", "pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\n")], &["a", "b"]),
    ("path_safe", &[("src/lib.rs", "#[path=\"imp.rs\"]pub mod m;\npub mod n;\npub fn run(x:u8)->u8{if x>1{m::a(x)}else{x}}\n"), ("src/imp.rs", "pub fn a(x:u8)->u8{x}\n"), ("src/n.rs", "pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\n")], &["a", "b"]),
    ("filename_type", &[("src/lib.rs", "pub mod left;pub mod right;\npub fn run(x:u8)->u8{if x>1{left::S::a(x)}else{x}}\n"), ("src/left.rs", "pub struct S;\nimpl S{pub fn a(x:u8)->u8{if x>1{Self::b(x-1)}else{x}}pub fn b(x:u8)->u8{if x>1{Self::a(x-1)}else{x}}}\n"), ("src/right.rs", "pub struct S;impl S{pub fn a(x:u8)->u8{x}}")], &["S::a", "S::b", "run"]),
];

#[test]
fn each_call_names_what_the_compiler_resolves() {
    let wrong: Vec<String> = CASES
        .iter()
        .filter_map(|(case, files, expected)| {
            let found = violations_in(files);
            (found != *expected).then(|| format!("{case}: {found:?}, expected {expected:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A call reaches its function however it is written: through a raw
/// identifier (`r#q()`), parentheses or a reference (`(q)()`, `(&q)()`), for
/// the dead-code check and TQ-003 alike (R4-14, R4-19).
#[test]
fn a_call_reaches_its_function_however_written() {
    for call in ["q()", "r#q()", "(q)()", "(&q)()"] {
        let dead =
            format!("pub fn q() -> u8 {{ 1 }}\n// qual:api\npub fn run() -> u8 {{ {call} }}\n");
        assert_eq!(super::dead_and_stale(&dead), (0, 0), "{call}");
        let tested = format!(
            "pub fn q() -> u8 {{ 1 }}\n// qual:api\npub fn run() -> u8 {{ q() }}\n\
             #[test]\nfn t() {{ assert_eq!({call}, 1); }}\n"
        );
        assert!(
            !super::test_reach::untested(&tested).contains(&"q".to_string()),
            "{call}"
        );
        let untested = format!(
            "pub fn q() -> u8 {{ 1 }}\n// qual:api\npub fn run() -> u8 {{ {call} }}\n\
             // qual:api\npub fn other() -> u8 {{ 1 }}\n#[test]\nfn t() {{ assert_eq!(other(), 1); }}\n"
        );
        assert!(
            super::test_reach::untested(&untested).contains(&"q".to_string()),
            "{call}"
        );
    }
}

/// A raw name means the same as the plain one wherever it is written: in a
/// `use` (`use m::r#match as pick;`) and in a macro's own syntax.
#[test]
fn a_raw_name_counts_like_a_plain_one() {
    for (raw, plain) in [
        (
            "pub mod m { pub fn r#match(x: u32) -> u32 { x } }\nuse m::r#match as pick;\n// qual:api\npub fn run() -> u32 { pick(1) }\n",
            "pub mod m { pub fn matcher(x: u32) -> u32 { x } }\nuse m::matcher as pick;\n// qual:api\npub fn run() -> u32 { pick(1) }\n",
        ),
        (
            "macro_rules! dsl { ($($t:tt)*) => { 0u32 }; }\nfn r#match(x: u32) -> u32 { x }\n// qual:api\npub fn run() -> u32 { dsl!(@ r#match(1)) }\n",
            "macro_rules! dsl { ($($t:tt)*) => { 0u32 }; }\nfn matcher(x: u32) -> u32 { x }\n// qual:api\npub fn run() -> u32 { dsl!(@ matcher(1)) }\n",
        ),
    ] {
        assert_eq!(super::dead_and_stale(raw), super::dead_and_stale(plain), "{raw}");
    }
}

/// A call through a `type` alias (`type Alias = S; Alias::a()`) is no own
/// call: the alias is not followed to the type it names, so `run` is not
/// reported (a missed finding; a `use S as Alias` is followed).
#[test]
fn a_call_through_a_type_alias_is_not_followed_known_limit() {
    let code = "pub struct S;\nimpl S{pub fn a(x:u8)->u8{if x>1{Self::b(x-1)}else{x}}pub fn b(x:u8)->u8{if x>1{Self::a(x-1)}else{x}}}\n\
                type Alias=S;\npub fn run(x:u8)->u8{if x>1{Alias::a(x)}else{x}}\n";
    assert_eq!(
        super::violations_in(&[("src/lib.rs", code)]),
        ["S::a", "S::b"]
    );
}

/// Under `strict_closures` the body of a closure counts: a closure's
/// parameter named like a function is a value there, and calling it calls
/// no own function.
#[test]
fn a_closure_parameter_is_a_value_under_strict_closures() {
    let mut config = crate::config::Config::default();
    config.strict_closures = true;
    let code = "pub fn a(x:u8)->u8{if x>1{b(x-1)}else{x}}\npub fn b(x:u8)->u8{if x>1{a(x-1)}else{x}}\n\
                pub fn run(x:u8)->u8{let f=|a: fn(u8)->u8| if x>1{a(x)}else{x}; f(id)}\npub fn id(x:u8)->u8{x}\n";
    let found = super::open_findings(code, config);
    let violations: Vec<&str> = found
        .iter()
        .filter(|(rule, _)| rule.contains("IOSP") || rule.contains("iosp"))
        .map(|(_, message)| message.as_str())
        .collect();
    assert!(
        !violations.iter().any(|m| m.contains("run")),
        "{violations:?}"
    );
    assert_eq!(violations.len(), 2, "{found:?}");
}
