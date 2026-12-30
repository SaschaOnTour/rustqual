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
    // an `impl Alias for S` after `use T as Alias` is not taken for `<S as T>::a`: the ring is missed.
    ("trait_name_ring", "pub struct S;pub trait T{fn a(x:u8)->u8;}\nuse T as Alias;\nimpl Alias for S{\nfn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl S{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{<S as T>::a(x-1)}else{x}}\n", &[]),
    // `G::<crate::C>` is not taken for `impl G<C>`, which may be another module's `C`: the ring is missed.
    ("g_ring_arg_crate", "pub struct G<T>(T);\npub struct C;use C as Alias;\nimpl G<C>{\npub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl G<u16>{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{G::<crate::C>::a(x-1)}else{x}}\n", &[]),
    // `G::<self::C>` likewise.
    ("g_ring_arg_self", "pub struct G<T>(T);\npub struct C;use C as Alias;\nimpl G<C>{\npub fn a(x:u8)->u8{if x>1{run(x-1)}else{x}}\n}\nimpl G<u16>{\npub fn a(x:u8)->u8{x}\n}\npub fn run(x:u8)->u8{if x>1{G::<self::C>::a(x-1)}else{x}}\n", &[]),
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
