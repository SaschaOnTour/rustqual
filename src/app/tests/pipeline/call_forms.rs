//! Calls whose form says which function they reach: a recursion a marked
//! function writes through an alias it also gives another function, a trait
//! named through parentheses, a reference, an alias or a raw name, a
//! trait's or a type's arguments (`T<u8>`, `G::<crate::C>`, `G::<'@'>`)
//! (#89 R6-01, R6-03 to R6-08).

/// A case, the functions reported as violations, and the lines of the
/// functions `run`'s edges in the call graph lead to.
type Case = (
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static [usize],
);

const CASES: &[Case] = &[
    ("merged_self", "pub mod other{\npub fn a(x:u8)->u8{x}\n}\n// qual:recursive\npub fn run(x:u8)->u8{\n{use crate::run as invoke;if x>1{invoke(x-1);} }\n{use crate::other::a as invoke;invoke(x)}}", &[], &[2]),
    ("merged_rev", "pub mod other{\npub fn a(x:u8)->u8{x}\n}\n// qual:recursive\npub fn run(x:u8)->u8{\n{use crate::other::a as invoke;invoke(x);}\n{use crate::run as invoke;if x>1{invoke(x-1)}else{x}}}", &[], &[2]),
    ("tr_safe_wrap", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nimpl T for S{\nfn a(x:u8)->u8{x}\n}\nimpl S{\npub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\npub fn run(x:u8)->u8{if x>1{(<S as T>::a)(x-1)}else{x}}\n", &[], &[3]),
    ("tr_safe_ref", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nimpl T for S{\nfn a(x:u8)->u8{x}\n}\nimpl S{\npub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\npub fn run(x:u8)->u8{if x>1{(&<S as T>::a)(x-1)}else{x}}\n", &[], &[3]),
    ("tr_ring_wrap", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nimpl T for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl S{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{(<S as T>::a)(x-1)}else{x}}\n", &["S::a", "run"], &[3]),
    ("tr_ring_ref", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nimpl T for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl S{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{(&<S as T>::a)(x-1)}else{x}}\n", &["S::a", "run"], &[3]),
    ("tr_safe_alias", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nimpl T for S{\nfn a(x:u8)->u8{x}\n}\nimpl S{\npub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nuse T as Alias;\npub fn run(x:u8)->u8{if x>1{<S as Alias>::a(x-1)}else{x}}\n", &[], &[3]),
    ("tr_ring_alias", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nimpl T for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl S{\npub fn a(x:u8)->u8{x}\n}\nuse T as Alias;\npub fn run(x:u8)->u8{if x>1{<S as Alias>::a(x-1)}else{x}}\n", &["S::a", "run"], &[3]),
    ("trait_name_safe", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nuse T as Alias;\nimpl Alias for S{\nfn a(x:u8)->u8{x}\n}\nimpl S{\npub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{x}}\n", &[], &[4]),
    // `impl Alias for S` after `use T as Alias` is read through its import:
    // the ring through it is found.
    ("trait_name_ring", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nuse T as Alias;\nimpl Alias for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl S{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{x}}\n", &["S::a", "run"], &[4]),
    ("raw_safe", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nimpl r#T for S{\nfn a(x:u8)->u8{x}\n}\nimpl S{\npub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{x}}\n", &[], &[3]),
    ("raw_ring", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nimpl r#T for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl S{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{x}}\n", &["S::a", "run"], &[3]),
    ("rawtype_safe", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nimpl T for S{\nfn a(x:u8)->u8{x}\n}\nimpl r#S{\npub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\npub fn run(x:u8)->u8{if x>1{S::a(x-1)}else{x}}\n", &["r#S::a", "run"], &[6]),
    ("rawtype_ring", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nimpl T for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl r#S{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{S::a(x-1)}else{x}}\n", &[], &[6]),
    ("tr_safe_args", "pub trait T<A>{fn a(x:u8)->u8;}\npub struct S;\nimpl T<u8> for S{\nfn a(x:u8)->u8{x}\n}\nimpl T<u16> for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl S{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{<S as T<u8>>::a(x-1)}else{x}}\n", &[], &[4, 7]),
    ("tr_safe_mod", "pub mod m{\npub trait T{fn a(x:u8)->u8;}}\npub mod n{\npub trait T{fn a(x:u8)->u8;}}\npub struct S;\nimpl m::T for S{\nfn a(x:u8)->u8{x}\n}\nimpl n::T for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl S{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{<S as m::T>::a(x-1)}else{x}}\n", &[], &[7, 10]),
    ("g_safe_arg_crate", "pub struct G<T>(T);\npub struct C;use C as Alias;\nimpl G<C>{\npub fn a(x:u8)->u8{x}\n}\nimpl G<u16>{\npub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\npub fn run(x:u8)->u8{if x>1{G::<crate::C>::a(x-1)}else{x}}\n", &[], &[4, 7]),
];

#[test]
fn a_call_reaches_what_its_form_names() {
    let wrong: Vec<String> = CASES
        .iter()
        .filter_map(|(case, code, expected, drawn)| {
            let found = super::violations_in(&[("src/lib.rs", code)]);
            let lines: Vec<usize> = super::callees_of(code, "run")
                .iter()
                .map(|p| p.line)
                .collect();
            (found != *expected || lines != *drawn)
                .then(|| format!("{case}: {found:?} {lines:?}, expected {expected:?} {drawn:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A call that names something a namesake elsewhere also matches, and the
/// violations reported: the namesake is never taken for it (review of the
/// R6 fixes: a foreign trait, a type or trait written alike in two modules,
/// a `char` argument in an inline module).
const NOT_NARROWED: &[(&str, &str, &[&str])] = &[
    // `<S as Default>::default()` of a derive is not an own trait's `default`.
    ("p1", "pub trait Make {\n    fn default() -> Self;\n}\n\n#[derive(Default)]\npub struct S(u8);\n\npub struct Other;\n\nimpl Other {\n    pub fn default() -> Other {\n        Other\n    }\n}\n\nimpl Make for S {\n    fn default() -> Self {\n        if ping(3) { S(1) } else { S(2) }\n    }\n}\n\npub fn ping(n: u8) -> bool {\n    if n == 0 { true } else { pong(n - 1) }\n}\n\npub fn pong(n: u8) -> bool {\n    if n == 0 { false } else { ping(n - 1) }\n}\n\npub fn caller(x: u8) -> S {\n    if x > 3 {\n        <S as Default>::default()\n    } else {\n        S(x)\n    }\n}\n", &["S::default", "ping", "pong"]),
    // `G::<crate::C>` in `mod m` is not `impl G<C>` of another module's `C`.
    ("p2", "pub struct G<X>(pub X);\npub struct C;\n\npub fn ping(n: u8) -> bool {\n    if n == 0 { true } else { pong(n - 1) }\n}\n\npub fn pong(n: u8) -> bool {\n    if n == 0 { false } else { ping(n - 1) }\n}\n\npub mod m {\n    impl crate::G<super::C> {\n        pub fn mk() -> u8 {\n            1\n        }\n    }\n\n    pub fn caller(x: u8) -> u8 {\n        if x > 0 {\n            crate::G::<crate::C>::mk()\n        } else {\n            0\n        }\n    }\n}\n\npub mod x {\n    pub struct C;\n\n    impl crate::G<C> {\n        pub fn mk() -> u8 {\n            if crate::ping(3) { 1 } else { 0 }\n        }\n    }\n}\n", &["ping", "pong", "x::G<C>::mk"]),
    // `<Self as fmt::Debug>::fmt` is not the `Display` impl's own `fmt`.
    ("p3", "use std::fmt;\n\n#[derive(Debug)]\npub struct S(pub u8);\n\nimpl fmt::Display for S {\n    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {\n        if f.alternate() {\n            write!(f, \"S\")\n        } else {\n            <Self as fmt::Debug>::fmt(self, f)\n        }\n    }\n}\n\npub struct Report;\n\nimpl Report {\n    pub fn fmt(&self) -> String {\n        String::from(\"report\")\n    }\n}\n\n#[test]\nfn shows() {\n    assert_eq!(format!(\"{:#}\", S(1)), \"S\");\n    assert_eq!(Report.fmt(), \"report\");\n}\n", &[]),
    // `<Self as T>` in `mod m` is not `impl T` of another module's `T`.
    ("p6", "pub struct S;\n\npub struct Other;\n\nimpl Other {\n    pub fn f() -> u8 {\n        7\n    }\n}\n\npub fn ping(n: u8) -> bool {\n    if n == 0 { true } else { pong(n - 1) }\n}\n\npub fn pong(n: u8) -> bool {\n    if n == 0 { false } else { ping(n - 1) }\n}\n\npub mod m {\n    pub trait T {\n        fn f() -> u8;\n    }\n\n    impl crate::S {\n        pub fn g(x: u8) -> u8 {\n            if x > 0 {\n                <Self as T>::f()\n            } else {\n                0\n            }\n        }\n    }\n}\n\npub mod n {\n    pub trait T {\n        fn f() -> u8;\n    }\n\n    impl T for crate::S {\n        fn f() -> u8 {\n            if crate::ping(3) { 1 } else { 0 }\n        }\n    }\n}\n\nimpl m::T for S {\n    fn f() -> u8 {\n        1\n    }\n}\n", &["n::S::f", "ping", "pong"]),
    // `m::G::<'<'>::a` stands in `m`, where `impl G<'<'>` is.
    ("p10", "pub fn ping(n: u8) -> bool {\n    if n == 0 { true } else { pong(n - 1) }\n}\n\npub fn pong(n: u8) -> bool {\n    if n == 0 { false } else { ping(n - 1) }\n}\n\npub mod m {\n    pub struct G<const X: char>;\n\n    impl G<'<'> {\n        pub fn a(x: u8) -> u8 {\n            x\n        }\n    }\n\n    impl G<'b'> {\n        pub fn a(x: u8) -> u8 {\n            if crate::ping(x) { 1 } else { 0 }\n        }\n    }\n}\n\npub fn run(x: u8) -> u8 {\n    if x > 1 { m::G::<'<'>::a(x - 1) } else { x }\n}\n\n#[test]\nfn t() {\n    assert_eq!(run(3), 2);\n    assert_eq!(m::G::<'b'>::a(1), 0);\n}\n", &["m::G<'b'>::a", "ping", "pong"]),
    // `<S as T>` through a glob of one of two traits named `T` may be either.
    ("several_safe", "pub mod m{\npub trait T{fn a(x:u8)->u8;}}\npub mod n{\npub trait T{fn a(x:u8)->u8;}}\npub struct S;\nimpl m::T for S{\nfn a(x:u8)->u8{x}\n}\nimpl n::T for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl S{\npub fn a(x:u8)->u8{x}\n}\nuse m::*;\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{x}}\n", &[]),
    // the default method of `trait r#T` answers `<S as T>::a`.
    ("raw_trait_default", "pub struct S;\npub trait r#T{fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\nimpl T for S{}\nimpl S{pub fn a(x:u8)->u8{x}}\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{x}}\n", &["r#T::a", "run"]),
    // ... and so does `impl r#T for S {}`, written out.
    ("raw_trait_default_raw_impl", "pub struct S;\npub trait r#T{fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\nimpl r#T for S{}\nimpl S{pub fn a(x:u8)->u8{x}}\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{x}}\n", &["r#T::a", "run"]),
    // `<S as T>::a` after `use m::T` is not `impl n::T for S`, though the `impl` of
    // `m::T` stands in another module.
    ("impl_elsewhere", "pub struct S;\nimpl S{\npub fn a(x:u8)->u8{x}\n}\npub mod m{\npub trait T{fn a(x:u8)->u8;}\nimpl T for super::S{\nfn a(x:u8)->u8{x}\n}\n}\npub mod n{\npub trait T{fn a(x:u8)->u8;}\n}\nimpl n::T for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nuse m::T;\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{x}}\n", &[]),
    // `<S as fmt::Debug>::fmt` of a derive is not the `fmt` of a trait `Debug`
    // another module's `S` has.
    ("derive_elsewhere", "use std::fmt;\n#[derive(Debug)]\npub struct S(pub u8);\npub fn show(s: &S, f: &mut fmt::Formatter<'_>) -> fmt::Result {\n    if s.0 > 1 { <S as fmt::Debug>::fmt(s, f) } else { Ok(()) }\n}\npub mod x {\n    pub trait Debug { fn fmt(&self) -> u8; }\n    pub struct S;\n    impl Debug for S {\n        fn fmt(&self) -> u8 { if crate::ping(3) { 1 } else { 0 } }\n    }\n}\npub fn ping(n: u8) -> bool { if n == 0 { true } else { pong(n - 1) } }\npub fn pong(n: u8) -> bool { if n == 0 { false } else { ping(n - 1) } }\n", &["ping", "pong", "x::S::fmt"]),
    // The `>` of `fn() -> crate::C` in a type argument closes no bracket.
    ("lit_arrow_safe", "pub struct G<T>(T);\npub struct C;\nimpl G<fn()->crate::C>{pub fn a(x:u8)->u8{x}\n}\nimpl G<u16>{pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\npub fn run(x:u8)->u8{if x>1{G::<fn()->crate::C>::a(x-1)}else{x}}\n", &[]),
    // `<S as Default>::default()` of a derive beside an `impl Default for Other`:
    // another trait's `default` of `S` is not what it reaches.
    ("derive_beside_default", "pub trait Make { fn default() -> Self; }\n#[derive(Default)]\npub struct S(u8);\npub struct Other;\nimpl Default for Other { fn default() -> Self { Other } }\nimpl Make for S { fn default() -> Self { if ping(3) { S(1) } else { S(2) } } }\npub fn ping(n: u8) -> bool { if n == 0 { true } else { pong(n - 1) } }\npub fn pong(n: u8) -> bool { if n == 0 { false } else { ping(n - 1) } }\npub fn caller(x: u8) -> S { if x > 3 { <S as Default>::default() } else { S(x) } }\n", &["S::default", "ping", "pong"]),
    // `<S as T>::a()` where a macro writes `impl T for S`: the violating `a`
    // of `impl U for S` is another trait's, not what it reaches.
    ("macro_impl_beside_other_trait", "/// Two functions with logic that call each other: neither can be excused.\npub fn ping(x: u8) -> u8 {\n    if x > 0 { pong(x - 1) } else { 0 }\n}\npub fn pong(x: u8) -> u8 {\n    if x > 0 { ping(x - 1) } else { 1 }\n}\n\npub trait T {\n    fn a(x: u8) -> u8;\n}\npub trait U {\n    fn a(x: u8) -> u8;\n}\n\nmacro_rules! impl_t {\n    ($t:ty) => {\n        impl T for $t {\n            fn a(x: u8) -> u8 {\n                x\n            }\n        }\n    };\n}\n\npub struct S;\nimpl_t!(S);\nimpl U for S {\n    fn a(x: u8) -> u8 {\n        if ping(x) > 1 { 1 } else { 0 }\n    }\n}\n\npub struct Other;\nimpl T for Other {\n    fn a(x: u8) -> u8 {\n        x + 1\n    }\n}\nimpl Other {\n    pub fn a(x: u8) -> u8 {\n        x + 2\n    }\n}\n\n/// Calls the `a` the macro writes for `S` (returns `x`): an Operation.\npub fn caller(n: u8) -> u8 {\n    if n > 0 { <S as T>::a(n) } else { 0 }\n}\n", &["S::a", "ping", "pong"]),
    // A trait of `std` reaches no own trait's function of its name (an
    // inherent namesake makes `S::fmt` an own call at all).
    // `std::fmt::Debug` written out: the derive answers, not `own::Debug`.
    ("std_path", "use std::fmt;\n#[derive(Debug)]\npub struct S(pub u8);\nimpl S{pub fn fmt(x:u8)->u8{x}}\npub mod own{\npub trait Debug{fn fmt(&self)->u8;}}\nimpl own::Debug for S{fn fmt(&self)->u8{if crate::ping(3){1}else{0}}}\npub fn show(s:&S,f:&mut fmt::Formatter<'_>)->fmt::Result{if s.0>1{<S as std::fmt::Debug>::fmt(s,f)}else{Ok(())}}\npub fn ping(n:u8)->bool{if n==0{true}else{pong(n-1)}}\npub fn pong(n:u8)->bool{if n==0{false}else{ping(n-1)}}\n", &["S::fmt", "ping", "pong"]),
    // The same with a leading `::`.
    ("std_path_leading_colon", "use std::fmt;\n#[derive(Debug)]\npub struct S(pub u8);\nimpl S{pub fn fmt(x:u8)->u8{x}}\npub mod own{\npub trait Debug{fn fmt(&self)->u8;}}\nimpl own::Debug for S{fn fmt(&self)->u8{if crate::ping(3){1}else{0}}}\npub fn show(s:&S,f:&mut fmt::Formatter<'_>)->fmt::Result{if s.0>1{<S as ::std::fmt::Debug>::fmt(s,f)}else{Ok(())}}\npub fn ping(n:u8)->bool{if n==0{true}else{pong(n-1)}}\npub fn pong(n:u8)->bool{if n==0{false}else{ping(n-1)}}\n", &["S::fmt", "ping", "pong"]),
    // `fmt::Debug` after `use std::fmt`: read through the import.
    ("std_path_through_import", "use std::fmt;\n#[derive(Debug)]\npub struct S(pub u8);\nimpl S{pub fn fmt(x:u8)->u8{x}}\npub mod own{\npub trait Debug{fn fmt(&self)->u8;}}\nimpl own::Debug for S{fn fmt(&self)->u8{if crate::ping(3){1}else{0}}}\npub fn show(s:&S,f:&mut fmt::Formatter<'_>)->fmt::Result{if s.0>1{<S as fmt::Debug>::fmt(s,f)}else{Ok(())}}\npub fn ping(n:u8)->bool{if n==0{true}else{pong(n-1)}}\npub fn pong(n:u8)->bool{if n==0{false}else{ping(n-1)}}\n", &["S::fmt", "ping", "pong"]),
    // Another trait's default method of the same name is no `<S as Default>`.
    ("other_trait_default", "pub trait Make { fn default() -> u8 { if crate::ping(3) { 1 } else { 0 } } }\n#[derive(Default)]\npub struct S(u8);\nimpl Make for S {}\npub struct Other;\nimpl Other { pub fn default() -> Other { Other } }\npub fn ping(n: u8) -> bool { if n == 0 { true } else { pong(n - 1) } }\npub fn pong(n: u8) -> bool { if n == 0 { false } else { ping(n - 1) } }\npub fn caller(x: u8) -> S { if x > 3 { <S as Default>::default() } else { S(x) } }\n", &["Make::default", "ping", "pong"]),
    // A trait call whose `impl` is spelled otherwise than the call, or not
    // visible as an `impl` of the item at all: the default left over alone
    // is no answer.
    // a value import named like the trait (#89 R8).
    ("value_safe_checked", "pub struct S;impl S{\npub fn a(x:u8)->u8{x}\n}\npub trait T{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\npub mod v{pub fn F(){}}\nuse v::F as T;\nimpl T for S{\nfn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{<S as crate::T>::a(x-1)}else{x}}\n\n#[test]fn check(){assert_eq!(run(3),2);}\n", &[]),
    // a macro import named like the trait (#89 R8).
    ("macro_safe_checked", "pub struct S;impl S{\npub fn a(x:u8)->u8{x}\n}\npub trait T{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nmacro_rules! x{()=>{}} pub(crate) use x as T;\nimpl T for S{\nfn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{<S as crate::T>::a(x-1)}else{x}}\n\n#[test]fn check(){assert_eq!(run(3),2);}\n", &[]),
    // a value import at the call (#89 R8).
    ("fn_local_checked", "pub struct S;impl S{\npub fn a(x:u8)->u8{x}\n}\npub trait T{fn a(x:u8)->u8;}\npub trait F{fn a(x:u8)->u8;}\nimpl T for S{\nfn a(x:u8)->u8{x}\n}\nimpl F for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\npub mod v{pub fn F(){}}\npub fn run(x:u8)->u8{use crate::v::F as T;if x>1{<S as T>::a(x-1)}else{x}}\n\n#[test]fn check(){assert_eq!(run(3),2);}\n", &[]),
    // a value import at the call, at module level (#89 R8).
    ("fn_root", "pub struct S;impl S{\npub fn a(x:u8)->u8{x}\n}\npub trait T{fn a(x:u8)->u8;}\npub trait F{fn a(x:u8)->u8;}\nimpl crate::T for S{\nfn a(x:u8)->u8{x}\n}\nimpl F for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\npub mod v{pub fn F(){}}\nuse crate::v::F as T;\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{x}}\n\n#[test]fn check(){assert_eq!(run(2),1);}\n", &[]),
    // a blanket impl (#89 R8).
    ("blanket_checked", "pub struct S;impl S{\npub fn a(x:u8)->u8{x}\n}\npub trait T{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl<U> T for U{fn a(x:u8)->u8{x}}\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{x}}\n\n#[test]fn check(){assert_eq!(run(3),2);}\n", &[]),
    // a bounded blanket impl (#89 R8).
    ("bounded", "#[derive(Clone,Copy)]\npub struct S;impl S{\npub fn a(x:u8)->u8{x}\n}\npub trait T{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl<U:Copy> T for U{fn a(x:u8)->u8{x}}\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{x}}\n\n#[test]fn check(){assert_eq!(run(2),1);}\n", &[]),
    // an impl for an import of the type (#89 R8).
    ("owner_checked", "pub struct S;impl S{\npub fn a(x:u8)->u8{x}\n}\npub trait T{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nuse S as Alias;\nimpl T for Alias{fn a(x:u8)->u8{x}}\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{x}}\n\n#[test]fn check(){assert_eq!(run(3),2);}\n", &[]),
    // `impl self::A` of an alias (#89 R8).
    ("import_selfalias_safe_checked", "pub struct S;impl S{\npub fn a(x:u8)->u8{x}\n}\npub mod m{\npub trait T{\nfn a(x:u8)->u8{if x>1{crate::run(x-1)}else{x}}\n}\n}\nuse crate::m::T as A;\nimpl self::A for S{\nfn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{<S as m::T>::a(x-1)}else{x}}\n\n#[test]fn check(){assert_eq!(run(3),2);}\n", &[]),
    // `impl facade::A` of a re-export (#89 R8).
    ("import_rex_safe_checked", "pub struct S;impl S{\npub fn a(x:u8)->u8{x}\n}\npub mod m{\npub trait T{\nfn a(x:u8)->u8{if x>1{crate::run(x-1)}else{x}}\n}\n}\nmod facade{pub use crate::m::T as A;}\nimpl facade::A for S{\nfn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{<S as m::T>::a(x-1)}else{x}}\n\n#[test]fn check(){assert_eq!(run(3),2);}\n", &[]),
    // an impl through a glob re-export (#89 R8).
    ("import_glob_safe", "pub struct S;impl S{\npub fn a(x:u8)->u8{x}\n}\npub mod m{\npub trait T{\nfn a(x:u8)->u8{if x>1{crate::run(x-1)}else{x}}\n}\n}\npub mod facade{pub use crate::m::T as A;}\nuse facade::*;\nimpl A for S{\nfn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{<S as m::T>::a(x-1)}else{x}}\n\n#[test]fn check(){assert_eq!(run(2),1);}\n", &[]),
    // Another trait's `impl`, written with an alias spelled like the call's
    // trait, is no candidate; the real `impl` a macro writes is out of sight
    // (#89 R8 review).
    ("alias_of_another_trait_at_the_impl", "pub mod real {\n    pub trait T {\n        fn f(x: u8) -> u8;\n    }\n}\npub mod other_trait {\n    pub trait Other {\n        fn f(x: u8) -> u8;\n    }\n}\nmacro_rules! imp {\n    ($t:ty) => {\n        impl crate::real::T for $t {\n            fn f(x: u8) -> u8 {\n                x\n            }\n        }\n    };\n}\npub struct S;\nimp!(S);\npub mod elsewhere {\n    use crate::other_trait::Other as T;\n    pub struct S;\n    impl T for S {\n        fn f(x: u8) -> u8 {\n            if crate::ping(x) { 1 } else { 0 }\n        }\n    }\n}\npub fn run(v: u8) -> u8 {\n    if v > 1 { <S as real::T>::f(v) } else { 0 }\n}\npub fn ping(n: u8) -> bool {\n    if n == 0 { true } else { pong(n - 1) }\n}\npub fn pong(n: u8) -> bool {\n    if n == 0 { false } else { ping(n - 1) }\n}\npub struct Other;\nimpl Other { pub fn f(x: u8) -> u8 { x } }\n", &["elsewhere::S::f", "ping", "pong"]),
    ("alias_of_another_trait_at_the_call", "pub mod a {\n    pub trait Thing {\n        fn f(x: u8) -> u8;\n    }\n}\npub mod b {\n    pub trait T {\n        fn f(x: u8) -> u8;\n    }\n}\nmacro_rules! imp {\n    ($t:ty) => {\n        impl crate::a::Thing for $t {\n            fn f(x: u8) -> u8 {\n                x\n            }\n        }\n    };\n}\npub struct S;\nimp!(S);\npub mod other {\n    pub struct S;\n    impl crate::b::T for S {\n        fn f(x: u8) -> u8 {\n            if crate::ping(x) { 1 } else { 0 }\n        }\n    }\n}\nuse a::Thing as T;\npub fn run(v: u8) -> u8 {\n    if v > 1 { <S as T>::f(v) } else { 0 }\n}\npub fn ping(n: u8) -> bool {\n    if n == 0 { true } else { pong(n - 1) }\n}\npub fn pong(n: u8) -> bool {\n    if n == 0 { false } else { ping(n - 1) }\n}\npub struct Other;\nimpl Other { pub fn f(x: u8) -> u8 { x } }\n", &["other::S::f", "ping", "pong"]),
    // Another trait's default (`O::a`, written out for `S`) does not answer
    // `<S as T>::a` (#89 R8 review).
    ("default_of_another_trait", "pub struct S; impl S{pub fn a(x:u8)->u8{x}}\npub trait T{fn a(x:u8)->u8;}\npub trait O{fn a(x:u8)->u8{x}}\nimpl T for S{fn a(x:u8)->u8{if crate::ping(x){1}else{0}}}\nimpl O for S{}\npub fn ping(n:u8)->bool{if n==0{true}else{pong(n-1)}}\npub fn pong(n:u8)->bool{if n==0{false}else{ping(n-1)}}\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x)}else{0}}\n", &["S::a", "ping", "pong", "run"]),
];

#[test]
fn a_namesake_elsewhere_is_not_taken_for_what_a_call_names() {
    for (case, code, expected) in NOT_NARROWED {
        assert_eq!(
            super::violations_in(&[("src/lib.rs", code)]),
            *expected,
            "{case}"
        );
    }
}
