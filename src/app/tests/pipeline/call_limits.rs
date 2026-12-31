//! What the name-based resolver still gets wrong, pinned so a change shows
//! (#89 R5-08 to R5-22, R6-09): a path whose head names an item of the
//! same name in another module, an alias or a glob a body declares. Some
//! report a function no call reaches (the outer `a` of `false_alias`),
//! others miss one. A resolver that knows what each path names (#95, the
//! SCIP index) is the answer, not another rule by name.

use crate::domain::findings::TqFindingKind;

/// A case, what goes wrong, and the violations reported.
const NAMED_ELSEWHERE: &[(&str, &str, &[&str])] = &[
    // `m::a` is taken for the `a` of a type `m` in another module.
    ("cross_m", "pub mod m{\npub fn a(x:u8)->u8{x}\n}\npub mod elsewhere{\npub struct m;impl m{\npub fn a(x:u8)->u8{if x>1{crate::run(x-1)}else{x}}\n}\n}\npub fn run(x:u8)->u8{if x>1{m::a(x-1)}else{x}}\n", &["elsewhere::m::a", "run"]),
    // `Alias::b` is taken for the `b` of another module's `S`.
    ("extend_false", "pub mod m{\npub struct S;impl S{\npub fn a(x:u8)->u8{x}\n}\n}\nuse crate::m::S as Alias;\nimpl Alias{pub fn b(x:u8)->u8{x}}\npub fn run(x:u8)->u8{if x>1{Alias::b(x-1)}else{x}}\npub mod noise{\npub struct S;impl S{\npub fn b(x:u8)->u8{if x>1{crate::run(x-1)}else{x}}\n}\n}\n", &["noise::S::b", "run"]),
    // a body's `use m::a as invoke` of a module the body declares is taken for the outer `a`.
    ("false_alias", "pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\npub fn run(x:u8)->u8{\npub mod m{\npub fn a(x:u8)->u8{x}\n}\nuse m::a as invoke;{if x>1{invoke(x-1)}else{x}}}", &["a", "run"]),
    // `super::a` inside a module a body declares is taken for the outer `a`.
    ("false_super", "pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\npub fn run(x:u8)->u8{\npub mod inner{\npub fn a(x:u8)->u8{x}\npub mod n{\npub fn b(x:u8)->u8{if x>1{super::a(x-1)}else{x}}\n}\n}\n{if x>1{inner::n::b(x-1)}else{x}}}", &["a", "inner::n::b", "run"]),
    // a glob of the workspace beside a local `a` hides the local one.
    ("false_glob", "pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\npub mod other{\npub fn unrelated(){}}\npub fn run(x:u8)->u8{\npub fn a(x:u8)->u8{x}\n{use crate::other::*;if x>1{a(x-1)}else{x}}}", &["a", "run"]),
    // `crate::a` after `pub use inner::safe as a` is taken for another module's `a`.
    ("rex_false", "pub mod inner{\npub fn safe(x:u8)->u8{x}}\npub use inner::safe as a;\npub fn run(x:u8)->u8{if x>1{crate::a(x-1)}else{x}}\npub mod decoy{\npub fn a(x:u8)->u8{if x>1{crate::run(x-1)}else{x}}\n}\n", &["decoy::a", "run"]),
    // `Self::a` answered by a trait's default method is taken for another module's `S::a`.
    ("def_ring_normal", "pub struct S;pub trait T{fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl T for S{}\nimpl S{pub fn b(x:u8)->u8{if x>1{Self::a(x-1)}else{x}}\n}\npub fn run(x:u8)->u8{if x>1{S::b(x-1)}else{x}}\npub mod noise{\npub struct S;impl S{\npub fn a(x:u8)->u8{x}\n}\n}\n", &[]),
    // a type argument behind an alias (`G::<Alias>`) is not followed.
    ("g_ring_arg_ali", "pub struct G<T>(T);\npub struct C;use C as Alias;\nimpl G<C>{\npub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl G<u16>{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{G::<Alias>::a(x-1)}else{x}}\n", &[]),
    // `G::<crate::C>` is not taken for `impl G<C>`, which may be another module's `C`: the ring is missed.
    ("g_ring_arg_crate", "pub struct G<T>(T);\npub struct C;use C as Alias;\nimpl G<C>{\npub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl G<u16>{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{G::<crate::C>::a(x-1)}else{x}}\n", &[]),
    // `G::<self::C>` likewise.
    ("g_ring_arg_self", "pub struct G<T>(T);\npub struct C;use C as Alias;\nimpl G<C>{\npub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl G<u16>{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{G::<self::C>::a(x-1)}else{x}}\n", &[]),
    // `G::<'@'>::a` is not told from another `impl G<..>`: the ring is missed.
    ("const_at", "pub struct G<const C:char>;\nimpl G<'a'>{\npub fn a(x:u8)->u8{x}\n}\nimpl G<'@'>{\npub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\npub fn run(x:u8)->u8{if x>1{G::<'@'>::a(x-1)}else{x}}\n", &[]),
    // `G::<'<'>::a` likewise.
    ("const_lt", "pub struct G<const C:char>;\nimpl G<'a'>{\npub fn a(x:u8)->u8{x}\n}\nimpl G<'<'>{\npub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\npub fn run(x:u8)->u8{if x>1{G::<'<'>::a(x-1)}else{x}}\n", &[]),
    // `G::<r#u8>::a` likewise.
    ("g_ring_rawarg", "pub struct G<T>(T);\npub struct C;use C as Alias;\nimpl G<u8>{\npub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl G<u16>{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{G::<r#u8>::a(x-1)}else{x}}\n", &[]),
    // `G::<u8>::a` of an `impl G<r#u8>` likewise.
    ("g_ring_rawdecl", "pub struct G<T>(T);\npub struct C;use C as Alias;\nimpl G<r#u8>{\npub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl G<u16>{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{G::<u8>::a(x-1)}else{x}}\n", &[]),
    // `m::G::<'<'>::a` in an inline module likewise.
    ("p7", "pub mod m {\n    pub struct G<const X: char>;\n\n    impl G<'<'> {\n        pub fn a(x: u8) -> u8 {\n            if x > 1 { crate::run(x - 1) } else { x }\n        }\n    }\n\n    impl G<'b'> {\n        pub fn a(x: u8) -> u8 {\n            x\n        }\n    }\n}\n\npub fn run(x: u8) -> u8 {\n    if x > 1 { m::G::<'<'>::a(x - 1) } else { x }\n}\n\n#[test]\nfn t() {\n    assert_eq!(run(3), 1);\n    assert_eq!(m::G::<'b'>::a(1), 1);\n}\n", &[]),
    // `impl crate::G<u8>` in another module than `G`: a path call reaches
    // the module it names alone, so the safe `a` there is not among the
    // candidates (as on main; #60, #95).
    ("split_impl_elsewhere", "pub struct G<T>(T);\nimpl G<u16>{pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nmod ext{impl crate::G<u8>{pub fn a(x:u8)->u8{x}\n}}\npub fn run(x:u8)->u8{if x>1{G::<u8>::a(x-1)}else{x}}\n\n", &["G<u16>::a", "run"]),
];

#[test]
fn a_path_to_a_namesake_elsewhere_is_misread_known_limit() {
    for (case, code, expected) in NAMED_ELSEWHERE {
        assert_eq!(
            super::violations_in(&[("src/lib.rs", code)]),
            *expected,
            "{case}"
        );
    }
}

/// Calls through a trait whose `impl` or default closes a ring with the
/// caller, none of it marked: it is missed. A call through a trait
/// (`<S as T>::a`, however written: in parentheses, by reference, through an
/// alias, a raw name, with arguments or a path) may reach every function of
/// its name and excuses its caller, so no `impl` is blamed for it, an
/// unmarked ring through it is not found and `dot` draws no edge for it
/// (a marked ring is, `recursive_rings`). Every rule by name picked a wrong
/// `impl` somewhere (#89 R4 to R9); #95 knows which one the compiler takes.
const THROUGH_A_TRAIT: &[(&str, &str)] = &[
    ("tr_ring_wrap", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nimpl T for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl S{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{(<S as T>::a)(x-1)}else{x}}\n"),
    ("tr_ring_ref", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nimpl T for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl S{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{(&<S as T>::a)(x-1)}else{x}}\n"),
    ("tr_ring_alias", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nimpl T for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl S{\npub fn a(x:u8)->u8{x}\n}\nuse T as Alias;\npub fn run(x:u8)->u8{if x>1{<S as Alias>::a(x-1)}else{x}}\n"),
    ("trait_name_ring", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nuse T as Alias;\nimpl Alias for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl S{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{x}}\n"),
    ("raw_ring", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nimpl r#T for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl S{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{x}}\n"),
    ("raw_trait_default", "pub struct S;\npub trait r#T{fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\nimpl T for S{}\nimpl S{pub fn a(x:u8)->u8{x}}\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{x}}\n"),
    ("raw_trait_default_raw_impl", "pub struct S;\npub trait r#T{fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\nimpl r#T for S{}\nimpl S{pub fn a(x:u8)->u8{x}}\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{x}}\n"),
    ("tr_ring_args", "pub trait T<A>{fn a(x:u8)->u8;}\npub struct S;\nimpl T<u8> for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl T<u16> for S{\nfn a(x:u8)->u8{x}\n}\nimpl S{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{<S as T<u8>>::a(x-1)}else{x}}\n"),
    ("tr_ring_mod", "pub mod m{\npub trait T{fn a(x:u8)->u8;}}\npub mod n{\npub trait T{fn a(x:u8)->u8;}}\npub struct S;\nimpl m::T for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl n::T for S{\nfn a(x:u8)->u8{x}\n}\nimpl S{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{<S as m::T>::a(x-1)}else{x}}\n"),
    ("crate_paths", "pub struct S;\nimpl S{\npub fn a(x:u8)->u8{x}\n}\npub mod m{\npub trait T{fn a(x:u8)->u8;}}\npub mod n{\npub trait T{fn a(x:u8)->u8;}}\nimpl crate::m::T for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl crate::n::T for S{\nfn a(x:u8)->u8{x}\n}\npub mod caller{\npub fn run(x:u8)->u8{if x>1{<crate::S as crate::m::T>::a(x-1)}else{x}}\n}\npub use caller::run;\n"),
    ("trait_named", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nimpl T for S{fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\nimpl S{pub fn a(x:u8)->u8{x}}\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{x}}\n"),
    ("trait_default_bad", "pub trait T { fn b(n: u8) -> u8 { if n > 0 { crate::q(n - 1) } else { 0 } } }\npub struct S;\nimpl S { pub fn b(n: u8) -> u8 { n } }\nimpl T for S {}\npub fn q(n: u8) -> u8 { if n > 1 { <S as T>::b(n - 1) } else { 0 } }\n"),
    ("trait_default_bad_impl_in_a_body", "pub trait T { fn b(n: u8) -> u8 { if n > 0 { crate::q(n - 1) } else { 0 } } }\npub struct S;\nimpl S { pub fn b(n: u8) -> u8 { impl T for S {} n } }\npub fn q(n: u8) -> u8 { if n > 1 { <S as T>::b(n - 1) } else { 0 } }\n"),
];

/// A trait, its `impl` and an inherent namesake declared in a body: a call
/// through the trait is no call of the inherent function, however the body
/// spells both as `S::a` (#89 R10-06). Without the trait the cycle stays.
#[test]
fn a_call_through_a_trait_in_a_body_reaches_no_inherent_namesake() {
    let body = |call: &str| {
        format!(
            "// qual:api\npub fn run(x:u8)->u8{{\nstruct S;\npub trait T{{fn a(x:u8)->u8;}}\nimpl T for S{{\nfn a(x:u8)->u8{{x}}\n}}\nimpl S{{pub fn a(x:u8)->u8{{if x>1{{crate::run(x-1)}}else{{x}}}}\n}}\nif x>1{{{call}(x-1)}}else{{x}}}}\n"
        )
    };
    let through = body("<S as T>::a");
    assert_eq!(
        super::violations_in(&[("src/lib.rs", &through)]),
        Vec::<String>::new()
    );
    assert!(super::callees_of(&through, "run").is_empty());
    let inherent = body("S::a");
    assert_eq!(
        super::violations_in(&[("src/lib.rs", &inherent)]),
        ["S::a", "run"]
    );
}

#[test]
fn a_ring_through_a_trait_is_missed_known_limit() {
    for (case, code) in THROUGH_A_TRAIT {
        assert_eq!(
            super::violations_in(&[("src/lib.rs", code)]),
            Vec::<String>::new(),
            "{case}"
        );
    }
    // Every spelling is a call through the trait: none reaches the safe
    // inherent `S::a` beside it either.
    let calling_run = THROUGH_A_TRAIT
        .iter()
        .filter(|(_, code)| code.contains("pub fn run"));
    for (case, code) in calling_run {
        let in_module = code.contains("pub mod caller");
        let run = if in_module { "caller::run" } else { "run" };
        assert!(super::callees_of(code, run).is_empty(), "{case}");
    }
}

/// A case, what goes wrong, and the functions reported untested.
const UNTESTED_BY_NAME: &[(&str, &str, &[&str])] = &[
    // `invoke()` after `use crate::lib::q as invoke` counts for an unrelated `fn invoke`.
    ("prod_alias_false", "pub mod lib{\npub fn q()->u8{1}}\npub mod decoy{\npub fn invoke()->u8{2}}\nuse crate::lib::q as invoke;\n// qual:api\npub fn run()->u8{invoke()}\n#[test]fn t(){assert_eq!(lib::q(),1);}", &["decoy::invoke"]),
    // `.q()` counts for every method `q`, also an uncalled one in another body.
    ("method_decoy_dot", "// qual:api\npub fn run()->u8{struct S;impl S{fn q(&self)->u8{1}}S.q()}\n// qual:api\npub fn other(){struct S;impl S{fn q(&self)->u8{2}}}\n// qual:api\npub fn third()->u8{1}\n#[test]fn t(){assert_eq!(third(),1);}", &["S::q", "S::q"]),
    // a call in a `#[cfg(test)]` helper no test runs counts as tested.
    ("unused_test", "pub struct B(pub u8);\nimpl B{pub fn q(&self)->u8{self.0}}\n// qual:api\npub fn run()->u8{B(1).q()}\n// qual:api\npub fn other()->u8{1}\n#[cfg(test)]fn unused(){B(1).q();}\n#[test]fn t(){assert_eq!(other(),1);}", &[]),
];

#[test]
fn a_call_by_name_tests_or_untests_a_namesake_known_limit() {
    for (case, code, expected) in UNTESTED_BY_NAME {
        let findings = super::analysed_as("src/lib.rs", code).findings;
        let untested: Vec<String> = findings
            .test_quality
            .into_iter()
            .filter(|f| f.kind == TqFindingKind::Untested && !f.common.suppressed)
            .map(|f| f.function_name)
            .collect();
        assert_eq!(untested, *expected, "{case}");
    }
}

/// A call that writes its type's arguments (`G::<u16>::a`, `<G<u16>>::a`,
/// through an alias or an import) reaches every `impl` of `G` alike: the
/// arguments as written are no proof of the type (an import may rebind
/// `C`, `'a'` is `'\x61'`), so a ring through one instance is missed, and a
/// caller of a violating instance beside a safe one is excused. Narrowing
/// by them was tried and reported functions that call the safe instance.
/// A case: its name, its files (path, source) and the violations it keeps.
type Case = (
    &'static str,
    &'static [(&'static str, &'static str)],
    &'static [&'static str],
);

const TYPE_ARGUMENTS: &[Case] = &[
    ("generic_ring", &[("src/lib.rs", "pub struct G<T>(pub T);\nimpl G<u8>{pub fn mk(x:u32)->u32{if x>0{G::<u8>::other(x-1)}else{0}} pub fn other(x:u32)->u32{if x>0{G::<u8>::mk(x-1)}else{0}}}\nimpl G<u16>{pub fn mk(x:u32)->u32{x+1}}\npub fn run(x:u32)->u32{if x>1{G::<u16>::mk(x)}else{0}}\n")], &[]),
    ("imported_generic", &[("src/lib.rs", "pub mod model;\npub mod ops;\npub mod other;\n"), ("src/model.rs", "pub struct G<T>(pub T);\nimpl G<u8> { pub fn mk(x: u8) -> u8 { if x > 2 { crate::other::bad(x) } else { 0 } } }\nimpl G<u16> { pub fn mk(x: u8) -> u8 { x + 1 } }\n"), ("src/ops.rs", "use crate::model::G;\npub fn a(x: u8) -> u8 { if x > 1 { G::<u16>::mk(x) } else { 0 } }\npub fn b(x: u8) -> u8 { if x > 1 { G::<u8>::mk(x) } else { 0 } }\n"), ("src/other.rs", "pub fn bad(x: u8) -> u8 { if x > 9 { crate::other::bad(x - 1) } else { x } }\n")], &["G<u8>::mk", "bad"]),
    ("generic_path_argument", &[("src/lib.rs", "pub mod m{pub struct One;pub struct Two;}\npub struct G<T>(T);\nimpl G<m::One>{pub fn a(x:u8)->u8{x}}\nimpl G<m::Two>{pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\npub fn run(x:u8)->u8{if x>1{G::<m::Two>::a(x-1)}else{x}}\n")], &[]),
    ("generic_qualified", &[("src/lib.rs", "pub struct G<T>(T);\nimpl G<u8>{pub fn a(x:u8)->u8{x}}\nimpl G<u16>{pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\npub fn run(x:u8)->u8{if x>1{<G<u16>>::a(x-1)}else{x}}\n")], &[]),
    ("generic_parenthesised", &[("src/lib.rs", "pub struct G<T>(T);\nimpl G<u8>{pub fn a(x:u8)->u8{x}}\nimpl G<u16>{pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\npub fn run(x:u8)->u8{if x>1{(G::<u16>::a)(x-1)}else{x}}\n")], &[]),
    ("generic_referenced", &[("src/lib.rs", "pub struct G<T>(T);\nimpl G<u8>{pub fn a(x:u8)->u8{x}}\nimpl G<u16>{pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\npub fn run(x:u8)->u8{if x>1{(&G::<u16>::a)(x-1)}else{x}}\n")], &[]),
    ("generic_alias", &[("src/lib.rs", "pub struct G<T>(T);\nimpl G<u8>{pub fn a(x:u8)->u8{x}}\nimpl G<u16>{pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\nuse G as Alias;\npub fn run(x:u8)->u8{if x>1{Alias::<u16>::a(x-1)}else{x}}\n")], &[]),
    ("generic_alias_qualified", &[("src/lib.rs", "pub struct G<T>(T);\nimpl G<u8>{pub fn a(x:u8)->u8{x}}\nimpl G<u16>{pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\nuse G as Alias;\npub fn run(x:u8)->u8{if x>1{<Alias<u16>>::a(x-1)}else{x}}\n")], &[]),
    ("generic_function_type", &[("src/lib.rs", "pub struct G<T>(T);\nimpl G<fn(u8)->u8>{pub fn a(x:u8)->u8{x}}\nimpl G<fn(u8)->u16>{pub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}}\npub fn run(x:u8)->u8{if x>1{G::<fn(u8)->u16>::a(x-1)}else{x}}\n")], &[]),
];

#[test]
fn a_call_through_type_arguments_reaches_every_instance_known_limit() {
    for (case, files, expected) in TYPE_ARGUMENTS {
        assert_eq!(super::violations_in(files), *expected, "{case}");
    }
}
