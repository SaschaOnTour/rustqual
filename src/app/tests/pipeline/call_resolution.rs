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
    ("marked_alias_twice", &[("src/lib.rs", "// qual:recursive\npub fn run(x:u8)->u8{if x>1{use crate::run as invoke;invoke(x-1)}else{use crate::m::a as invoke;invoke(x)}}\npub mod m{pub fn a(x:u8)->u8{if x>1{crate::run(x-1)}else{x}}}\n")], &["m::a", "run"]),
    ("qualified_type_path", &[("src/lib.rs", "pub mod m { pub struct S; impl S { pub fn a(x:u8)->u8{if x>1{crate::run(x-1)}else{x}} } }\npub struct S; impl S { pub fn a(x:u8)->u8{x} }\npub fn run(x:u8)->u8{if x>1{<m::S>::a(x-1)}else{x}}\n")], &["m::S::a", "run"]),
    ("qualified_type_crate", &[("src/lib.rs", "pub mod m { pub struct S; impl S { pub fn a(x:u8)->u8{if x>1{crate::run(x-1)}else{x}} } }\npub struct S; impl S { pub fn a(x:u8)->u8{x} }\npub fn run(x:u8)->u8{if x>1{<crate::m::S>::a(x-1)}else{x}}\n")], &["m::S::a", "run"]),
    ("qualified_type_rev", &[("src/lib.rs", "pub mod m { pub struct S; impl S { pub fn a(x:u8)->u8{x} } }\npub struct S; impl S { pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}} }\npub fn run(x:u8)->u8{if x>1{<m::S>::a(x-1)}else{x}}\n")], &[]),
    ("inherent_before_trait", &[("src/lib.rs", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nimpl T for S{fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\nimpl S{pub fn a(x:u8)->u8{x}}\npub fn run(x:u8)->u8{if x>1{S::a(x-1)}else{x}}\n")], &[]),
    ("trait_named", &[("src/lib.rs", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nimpl T for S{fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\nimpl S{pub fn a(x:u8)->u8{x}}\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{x}}\n")], &["S::a", "run"]),
    ("test_only_local_fn", &[("src/lib.rs", "pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\npub fn run(x:u8)->u8{#[cfg(test)]fn a(x:u8)->u8{x} if x>1{a(x-1)}else{x}}\n")], &["a", "run"]),
    ("test_only_local_mod", &[("src/lib.rs", "pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\npub fn run(x:u8)->u8{#[cfg(test)]mod m{pub fn a(x:u8)->u8{x}} #[cfg(test)]use m::a; if x>1{a(x-1)}else{x}}\n")], &["a", "run"]),
    ("generic_path_argument", &[("src/lib.rs", "pub mod m{pub struct One;pub struct Two;}\npub struct G<T>(T);\nimpl G<m::One>{pub fn a(x:u8)->u8{x}}\nimpl G<m::Two>{pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\npub fn run(x:u8)->u8{if x>1{G::<m::Two>::a(x-1)}else{x}}\n")], &["G<m :: Two>::a", "run"]),
    ("generic_path_argument_rev", &[("src/lib.rs", "pub mod m{pub struct One;pub struct Two;}\npub struct G<T>(T);\nimpl G<m::One>{pub fn a(x:u8)->u8{x}}\nimpl G<m::Two>{pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\npub fn run(x:u8)->u8{if x>1{G::<m::One>::a(x-1)}else{x}}\n")], &[]),
    ("generic_qualified", &[("src/lib.rs", "pub struct G<T>(T);\nimpl G<u8>{pub fn a(x:u8)->u8{x}}\nimpl G<u16>{pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\npub fn run(x:u8)->u8{if x>1{<G<u16>>::a(x-1)}else{x}}\n")], &["G<u16>::a", "run"]),
    ("generic_parenthesised", &[("src/lib.rs", "pub struct G<T>(T);\nimpl G<u8>{pub fn a(x:u8)->u8{x}}\nimpl G<u16>{pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\npub fn run(x:u8)->u8{if x>1{(G::<u16>::a)(x-1)}else{x}}\n")], &["G<u16>::a", "run"]),
    ("generic_referenced", &[("src/lib.rs", "pub struct G<T>(T);\nimpl G<u8>{pub fn a(x:u8)->u8{x}}\nimpl G<u16>{pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\npub fn run(x:u8)->u8{if x>1{(&G::<u16>::a)(x-1)}else{x}}\n")], &["G<u16>::a", "run"]),
    ("generic_alias", &[("src/lib.rs", "pub struct G<T>(T);\nimpl G<u8>{pub fn a(x:u8)->u8{x}}\nimpl G<u16>{pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\nuse G as Alias;\npub fn run(x:u8)->u8{if x>1{Alias::<u16>::a(x-1)}else{x}}\n")], &["G<u16>::a", "run"]),
    ("generic_alias_qualified", &[("src/lib.rs", "pub struct G<T>(T);\nimpl G<u8>{pub fn a(x:u8)->u8{x}}\nimpl G<u16>{pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\nuse G as Alias;\npub fn run(x:u8)->u8{if x>1{<Alias<u16>>::a(x-1)}else{x}}\n")], &["G<u16>::a", "run"]),
    ("generic_function_type", &[("src/lib.rs", "pub struct G<T>(T);\nimpl G<fn(u8)->u8>{pub fn a(x:u8)->u8{x}}\nimpl G<fn(u8)->u16>{pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\npub fn run(x:u8)->u8{if x>1{G::<fn(u8)->u16>::a(x-1)}else{x}}\n")], &["G<fn (u8) -> u16>::a", "run"]),
    ("local_beside_an_import", &[("src/lib.rs", "pub fn p(n: u8) -> u8 { if n > 0 { crate::c::a(n - 1) } else { 0 } }\npub mod m { pub fn a(n: u8) -> u8 { n } }\npub mod c {\npub fn a(n: u8) -> u8 { if n > 0 { crate::p(n - 1) } else { 0 } }\npub fn caller(z: u8) -> u8 { use crate::m::a; let k = if z > 1 { a(z) } else { 0 }; let j = { fn a(n: u8) -> u8 { n } a(z) }; k + j }\n}\n")], &["c::a", "p"]),
    ("inherent_of_another_type", &[("src/lib.rs", "pub trait T { fn a(n: u8) -> u8; }\npub fn q(n: u8) -> u8 { if n > 0 { m1::S::a(n - 1) } else { 0 } }\npub mod m1 {\n    pub struct S;\n    impl S { pub fn a(n: u8) -> u8 { if n > 0 { crate::q(n - 1) } else { 0 } } }\n}\npub mod m2 {\n    pub struct S;\n    impl crate::T for S { fn a(n: u8) -> u8 { n } }\n}\npub mod r { pub use crate::m2::S; }\npub fn caller(z: u8) -> u8 { use crate::T; if z > 1 { r::S::a(z) } else { 0 } }\n")], &["m1::S::a", "q"]),
    ("inherent_of_another_type_re_exported", &[("src/lib.rs", "pub trait Tr { fn x(n: u8) -> u8; fn y(n: u8) -> u8; }\npub fn p(n: u8) -> u8 { if n > 0 { crate::q::S::x(n - 1) } else { 0 } }\npub mod q {\n    pub struct S;\n    impl S { pub fn x(n: u8) -> u8 { if n > 0 { crate::p(n - 1) } else { 0 } } }\n}\npub mod m { pub struct S; }\npub mod r { pub use crate::m::S; }\npub mod n {\n    impl crate::Tr for crate::r::S {\n        fn x(n: u8) -> u8 { n }\n        fn y(z: u8) -> u8 { if z > 1 { Self::x(z) } else { 0 } }\n    }\n}\npub fn caller(z: u8) -> u8 { use crate::Tr; if z > 1 { r::S::x(z) } else { 0 } }\n")], &["p", "q::S::x"]),
    ("trait_default_named", &[("src/lib.rs", "pub trait T { fn a(n: u8) -> u8; fn b(n: u8) -> u8 { n } }\npub struct S;\nimpl S {\n    pub fn a(n: u8) -> u8 { if n > 0 { crate::q(n - 1) } else { 0 } }\n    pub fn b(n: u8) -> u8 { if n > 0 { crate::q(n - 1) } else { 0 } }\n}\npub fn q(n: u8) -> u8 { if n > 0 { S::a(n - 1) + S::b(n) } else { 0 } }\nimpl T for S { fn a(n: u8) -> u8 { n } }\npub fn via_trait(z: u8) -> u8 { if z > 1 { <S as T>::a(z) } else { 0 } }\npub fn via_default(z: u8) -> u8 { if z > 1 { <S as T>::b(z) } else { 0 } }\npub fn via_inherent(z: u8) -> u8 { if z > 1 { S::a(z) } else { 0 } }\n")], &["S::a", "S::b", "q", "via_inherent"]),
    ("trait_named_blanket_only", &[("src/lib.rs", "pub trait T { fn a(n: u8) -> u8; }\nimpl<X> T for X { fn a(n: u8) -> u8 { n } }\npub struct S;\nimpl S { pub fn a(n: u8) -> u8 { if n > 0 { crate::q(n - 1) } else { 0 } } }\npub fn q(n: u8) -> u8 { if n > 0 { S::a(n - 1) } else { 0 } }\npub fn caller(z: u8) -> u8 { if z > 1 { <S as T>::a(z) } else { 0 } }\n")], &["S::a", "q"]),
    ("trait_default_bad", &[("src/lib.rs", "pub trait T { fn b(n: u8) -> u8 { if n > 0 { crate::q(n - 1) } else { 0 } } }\npub struct S;\nimpl S { pub fn b(n: u8) -> u8 { n } }\nimpl T for S {}\npub fn q(n: u8) -> u8 { if n > 1 { <S as T>::b(n - 1) } else { 0 } }\n")], &["T::b", "q"]),
    ("qualified_type_leading_colon", &[("src/lib.rs", "pub mod m { pub struct S; impl S { pub fn a(x:u8)->u8 { if x>1 {crate::run(x-1)} else {x} } } }\npub fn run(x:u8)->u8 { if x>1 { <::m::S>::a(x-1) } else { x } }\n")], &[]),
    ("generic_function_argument_behind_a_module", &[("src/lib.rs", "pub mod k { pub fn f<T>(x: u8) -> u8 { if x > 1 { crate::run(x - 1) } else { x } } }\npub fn run(x: u8) -> u8 { if x > 1 { k::f::<u8>(x - 1) } else { x } }\n")], &["k::f", "run"]),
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

/// A raw name of a type or of a function that owns a body is its plain
/// name too: `r#S::a` calls `S`'s `a`, a test of `r#match()` reaches what
/// `r#match` calls, `struct r#S` is used by `S::q()` (R5-04, R5-12).
#[test]
fn a_raw_owner_counts_like_a_plain_one() {
    let rules = |code: &str| {
        let findings = super::analysed_as("src/lib.rs", code).findings;
        let open = |c: &crate::domain::Finding| (!c.suppressed).then(|| c.rule_id.clone());
        let iosp = findings.iosp.iter().filter_map(|f| open(&f.common));
        let dry = findings.dry.iter().filter_map(|f| open(&f.common));
        let tq = findings.test_quality.iter().filter_map(|f| open(&f.common));
        let mut all: Vec<String> = iosp.chain(dry).chain(tq).collect();
        all.sort();
        all
    };
    let test =
        "#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() { assert_eq!(super::CALL, 1); }\n}\n";
    for (raw, plain) in [
        (
            "pub struct r#S;\nimpl r#S { pub fn a(x: u8) -> u8 { if x > 1 { run(x - 1) } else { x } } }\npub fn run(x: u8) -> u8 { if x > 1 { r#S::a(x - 1) } else { x } }\n".to_string(),
            "pub struct S;\nimpl S { pub fn a(x: u8) -> u8 { if x > 1 { run(x - 1) } else { x } } }\npub fn run(x: u8) -> u8 { if x > 1 { S::a(x - 1) } else { x } }\n".to_string(),
        ),
        (
            "// qual:api\npub fn run() -> u8 { struct r#S; impl r#S { fn r#q() -> u8 { 1 } } S::q() }\n".to_string(),
            "// qual:api\npub fn run() -> u8 { struct S; impl S { fn q() -> u8 { 1 } } S::q() }\n".to_string(),
        ),
        (
            format!("pub fn target() -> u8 {{ 1 }}\npub fn r#match() -> u8 {{ target() }}\n{}", test.replace("CALL", "r#match()")),
            format!("pub fn target() -> u8 {{ 1 }}\npub fn matcher() -> u8 {{ target() }}\n{}", test.replace("CALL", "matcher()")),
        ),
        (
            format!("pub fn target() -> u8 {{ 1 }}\npub struct B;\nimpl B {{ pub fn r#match(&self) -> u8 {{ let _ = self; target() }} }}\n{}", test.replace("CALL", "B.r#match()")),
            format!("pub fn target() -> u8 {{ 1 }}\npub struct B;\nimpl B {{ pub fn matcher(&self) -> u8 {{ let _ = self; target() }} }}\n{}", test.replace("CALL", "B.matcher()")),
        ),
        (
            "pub struct r#S;\nimpl r#S { pub fn a(x: u8) -> u8 { if x > 1 { Self::b(x - 1) } else { x } } pub fn b(x: u8) -> u8 { if x > 1 { Self::a(x - 1) } else { x } } }\n".to_string(),
            "pub struct S;\nimpl S { pub fn a(x: u8) -> u8 { if x > 1 { Self::b(x - 1) } else { x } } pub fn b(x: u8) -> u8 { if x > 1 { Self::a(x - 1) } else { x } } }\n".to_string(),
        ),
        (
            format!("pub fn target() -> u8 {{ 1 }}\npub struct B;\nimpl B {{ pub fn r#match() -> u8 {{ target() }} }}\n{}", test.replace("CALL", "B::r#match()")),
            format!("pub fn target() -> u8 {{ 1 }}\npub struct B;\nimpl B {{ pub fn matcher() -> u8 {{ target() }} }}\n{}", test.replace("CALL", "B::matcher()")),
        ),
    ] {
        assert_eq!(rules(&raw), rules(&plain), "{raw}");
    }
}

/// Two calls written alike that their imports make two calls each reach
/// their own function, in either order, and `dot` draws both (R5-02).
#[test]
fn calls_written_alike_keep_their_own_targets() {
    let mods = "pub mod safe { pub fn a(x: u8) -> u8 { x } }\npub mod bad { pub fn a(x: u8) -> u8 { if x > 1 { crate::run(x - 1) } else { x } } }\n";
    let generic = "pub struct G<T>(T);\nimpl G<u8> { pub fn a(x: u8) -> u8 { x } }\nimpl G<u16> { pub fn a(x: u8) -> u8 { if x > 1 { run(x - 1) } else { x } } }\n";
    let run = |first: &str, second: &str| {
        format!("pub fn run(x: u8) -> u8 {{ if x > 1 {{ {first} }} else {{ {second} }} }}\n")
    };
    let cases = [
        (
            mods,
            "use crate::safe::a; a(x - 1)",
            "use crate::bad::a; a(x - 1)",
            ["bad::a", "run"],
        ),
        (
            mods,
            "use crate::safe::a as invoke; invoke(x - 1)",
            "use crate::bad::a as invoke; invoke(x - 1)",
            ["bad::a", "run"],
        ),
        (
            mods,
            "use crate::safe as m; m::a(x - 1)",
            "use crate::bad as m; m::a(x - 1)",
            ["bad::a", "run"],
        ),
        (
            generic,
            "G::<u8>::a(x - 1)",
            "G::<u16>::a(x - 1)",
            ["G<u16>::a", "run"],
        ),
    ];
    for (items, one, other, expected) in cases {
        for (first, second) in [(one, other), (other, one)] {
            let code = format!("{items}{}", run(first, second));
            assert_eq!(
                super::violations_in(&[("src/lib.rs", &code)]),
                expected,
                "{code}"
            );
            let drawn = super::callees_of(&code, "run");
            assert_eq!(drawn.len(), 2, "{code}: {drawn:?}");
        }
    }
    // A plain call and an imported one of the same name.
    let mixed = "pub fn a(x: u8) -> u8 { if x > 1 { run(x - 1) } else { x } }\npub mod safe { pub fn a(x: u8) -> u8 { x } }\n";
    for (first, second) in [
        ("use safe::a; a(x - 1)", "a(x - 1)"),
        ("a(x - 1)", "use safe::a; a(x - 1)"),
    ] {
        let code = format!("{mixed}{}", run(first, second));
        assert_eq!(
            super::violations_in(&[("src/lib.rs", &code)]),
            ["a", "run"],
            "{code}"
        );
    }
}

/// `Self::a` that a trait of the type answers, beside another module's
/// `S::a`, is drawn to the trait's function (R5-17).
#[test]
fn self_answered_by_a_trait_is_drawn_to_it() {
    let code = "pub struct S;pub trait T{fn a(x:u8)->u8{x}}\nimpl T for S{}\nimpl S{pub fn run(x:u8)->u8{if x>1{Self::a(x-1)}else{x}}}\n\
                pub mod other{pub struct S;impl S{pub fn a(x:u8)->u8{if x>1{Self::b(x-1)}else{x}} pub fn b(x:u8)->u8{if x>1{Self::a(x-1)}else{x}}}}\n";
    for code in [
        code.to_string(),
        code.replacen("Self::a(x-1)", "<Self as T>::a(x-1)", 1),
    ] {
        let drawn = super::callees_of(&code, "S::run");
        let lines: Vec<usize> = drawn.iter().map(|p| p.line).collect();
        assert_eq!(lines, [1], "{code}");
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
