//! A function declared in the body of a method is a function of its own, as
//! one in the body of a free function is: it is judged dead or untested like
//! any other, and its body is no part of the method's.

use super::open_findings;
use crate::config::Config;
use crate::domain::findings::TqFindingKind;

/// The open findings of `code`.
fn findings(code: &str) -> Vec<(String, String)> {
    open_findings(code, Config::default())
}

/// The functions TQ-003 reports untested in the library `code`.
fn untested(code: &str) -> Vec<String> {
    let findings = super::analysed_as("src/lib.rs", code).findings;
    let tq = findings.test_quality.into_iter();
    tq.filter(|f| f.kind == TqFindingKind::Untested)
        .map(|f| f.function_name)
        .collect()
}

/// Whether one of `found` has `rule` and mentions `name`.
fn has(found: &[(String, String)], rule: &str, name: &str) -> bool {
    found
        .iter()
        .any(|(r, message)| r.contains(rule) && message.contains(name))
}

#[test]
fn a_function_in_a_method_is_untested_as_in_a_free_function() {
    let tail = "// qual:api\npub fn other() -> u8 { 1 }\n\
                #[test]\nfn unrelated() { assert_eq!(other(), 1); }\n";
    for host in [
        "// qual:api\npub fn run(x: u8) -> u8 { fn leaf() -> u8 { 1 } x + leaf() }\n",
        "pub struct B(pub u8);\nimpl B {\n    // qual:api\n    \
         pub fn run(&self) -> u8 { fn leaf() -> u8 { 1 } self.0 + leaf() }\n}\n",
    ] {
        assert_eq!(untested(&format!("{host}{tail}")), ["leaf"], "{host}");
    }
}

#[test]
fn an_unused_function_in_a_method_is_dead() {
    for code in [
        "pub struct B;\nimpl B {\n    // qual:api\n    pub fn outer(&self) { fn inner() {} }\n}\n",
        "pub trait T {\n    fn outer(&self) { fn inner() {} }\n}\n",
    ] {
        let found = findings(code);
        assert!(has(&found, "dead_code", "inner"), "{code}: {found:?}");
    }
}

/// The test-quality findings of `code`, as (kind, function), sorted.
fn test_quality(code: &str) -> Vec<(TqFindingKind, String)> {
    let findings = super::analysed_as("src/lib.rs", code).findings;
    let mut found: Vec<(TqFindingKind, String)> = findings
        .test_quality
        .into_iter()
        .filter(|f| !f.common.suppressed)
        .map(|f| (f.kind, f.function_name))
        .collect();
    found.sort_by_key(|(kind, name)| (format!("{kind:?}"), name.clone()));
    found
}

const RUN: &str = "// qual:api\npub fn run() -> u8 { 1 }\n";

#[test]
fn a_function_a_test_declares_but_never_calls_is_not_the_test() {
    use TqFindingKind::{NoAssertion, NoSut};
    let asserts_inside = "#[test]\nfn t() { fn hidden() { assert_eq!(run(), 1); } }\n";
    let found = test_quality(&format!("{RUN}{asserts_inside}"));
    assert_eq!(found, [(NoAssertion, "t".into()), (NoSut, "t".into())]);
    let calls_inside = "#[test]\nfn t() { fn hidden() { run(); } assert!(true); }\n";
    let found = test_quality(&format!("{RUN}{calls_inside}"));
    assert_eq!(found, [(NoSut, "t".to_string())]);
}

/// The header of an `impl` in a test names its own type, not a use: a
/// method nothing calls is not the test either. A value of the type runs its
/// `Drop`, though.
#[test]
fn an_impl_a_test_declares_but_never_uses_is_not_the_test() {
    use TqFindingKind::NoSut;
    let unused =
        "#[test]\nfn t() { struct H; impl H { fn go(&self) -> u8 { run() } } assert!(true); }\n";
    assert_eq!(
        test_quality(&format!("{RUN}{unused}")),
        [(NoSut, "t".to_string())]
    );
    let dropped = "#[test]\nfn t() { struct G; impl Drop for G { fn drop(&mut self) { run(); } } \
                   let _g = G; assert!(true); }\n";
    assert_eq!(test_quality(&format!("{RUN}{dropped}")), []);
}

/// What an `impl` header in a body names besides its own type is used: a
/// function in a const generic argument, a production trait it implements.
#[test]
fn an_impl_header_in_a_body_still_uses_what_it_names_besides_its_type() {
    let header = "pub struct Buf<const N: usize>;\nconst fn size() -> usize { 4 }\n\
        pub trait Tr<const N: usize> { fn go(&self) -> usize; }\nconst fn width() -> usize { 2 }\n\
        // qual:api\npub fn run() -> usize {\n    \
        impl Buf<{ size() }> { pub fn len(&self) -> usize { 4 } }\n    \
        struct L;\n    impl Tr<{ width() }> for L { fn go(&self) -> usize { 2 } }\n    \
        Buf::<4>.len() + L.go()\n}\n";
    let found = findings(header);
    assert!(
        !has(&found, "dead_code", "size") && !has(&found, "dead_code", "width"),
        "{found:?}"
    );
    let hook = "pub trait Hook { fn fire(&self) -> u8; fn twice(&self) -> u8 { self.fire() * 2 } }\n\
        #[test]\nfn t() { struct L; impl Hook for L { fn fire(&self) -> u8 { 1 } } assert!(true); }\n";
    let no_sut = test_quality(hook)
        .into_iter()
        .any(|(k, _)| k == TqFindingKind::NoSut);
    assert!(!no_sut, "{:?}", test_quality(hook));
}

#[test]
fn a_function_a_test_declares_and_calls_is_part_of_it() {
    let helper = "#[test]\nfn t() { fn check() -> u8 { run() } assert_eq!(check(), 1); }\n";
    assert_eq!(test_quality(&format!("{RUN}{helper}")), []);
}

const B_AND_Q: &str = "pub struct B(pub u8);\nimpl B { pub fn q(&self) -> u8 { self.0 } }\n\
                       pub fn q() -> u8 { 1 }\n\
                       // qual:api\npub fn run() -> u8 { B(1).q() + q() }\n";

#[test]
fn what_an_uncalled_local_function_calls_is_not_reached() {
    let via = "// qual:api\npub fn via() -> u8 { fn unused() { B(1).q(); } q() }\n\
               #[test]\nfn t() { assert_eq!(via(), 1); }\n";
    assert_eq!(untested(&format!("{B_AND_Q}{via}")), ["B::q"]);
    let called = "// qual:api\npub fn via() -> u8 { fn used() { B(1).q(); } used(); q() }\n\
                  #[test]\nfn t() { assert_eq!(via(), 1); }\n";
    assert_eq!(
        untested(&format!("{B_AND_Q}{called}")),
        Vec::<String>::new()
    );
}

/// A trait impl's method or an exported method is used from outside; a
/// function declared in its body is not.
#[test]
fn an_unused_function_in_a_trait_impl_or_exported_method_is_dead() {
    for code in [
        "pub struct X;\nimpl std::fmt::Display for X {\n    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { fn inner() {} write!(f, \"x\") }\n}\n",
        "pub struct X;\n#[wasm_bindgen]\nimpl X {\n    pub fn outer(&self) { fn inner() {} }\n}\n",
    ] {
        let found = findings(code);
        assert!(has(&found, "dead_code", "inner"), "{code}: {found:?}");
    }
}
