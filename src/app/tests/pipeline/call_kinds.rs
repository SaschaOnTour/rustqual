//! A method call `.q()` runs a method, a plain call `q()` a free function:
//! TQ-003 does not let a test of the one count for the other (#91). What
//! cannot say which it runs, a name in a macro or behind a type, counts for
//! both, which can only hide a finding.

use super::test_reach::untested;

/// `B::q` and a free `q`, both called by `main`; the test is `body`.
fn namesakes(body: &str) -> String {
    format!(
        "pub struct B(pub u8);\nimpl B {{ pub fn q(&self) -> u8 {{ self.0 }} }}\n\
         pub fn q() -> u8 {{ 1 }}\n\
         fn helper() -> u8 {{ B(1).q() }}\n\
         fn main() {{ let _ = B(1).q() + q() + helper(); }}\n\
         #[cfg(test)]\nmod tests {{\n    #[test]\n    fn unit() {{ {body} }}\n}}\n"
    )
}

#[test]
fn a_test_of_a_free_function_does_not_test_a_method_of_its_name() {
    let found = untested(&namesakes("assert_eq!(super::q(), 1);"));
    assert!(found.contains(&"B::q".to_string()), "{found:?}");
    assert!(!found.contains(&"q".to_string()), "{found:?}");
}

#[test]
fn a_test_of_a_method_does_not_test_a_free_function_of_its_name() {
    let found = untested(&namesakes("assert_eq!(super::B(1).q(), 1);"));
    assert!(found.contains(&"q".to_string()), "{found:?}");
    assert!(!found.contains(&"B::q".to_string()), "{found:?}");
}

#[test]
fn a_method_call_a_test_reaches_through_a_helper_tests_the_method_only() {
    let found = untested(&namesakes("assert_eq!(super::helper(), 1);"));
    assert!(found.contains(&"q".to_string()), "{found:?}");
    assert!(!found.contains(&"B::q".to_string()), "{found:?}");
}

/// What a function declared in a test calls tests nothing while no test
/// calls that function: its method call does not turn the test's free call
/// of the name into one that may mean either (R4-03).
#[test]
fn an_uncalled_helper_in_a_test_does_not_widen_its_kinds() {
    for hidden in [
        "fn hidden() { let _ = super::B(1).q(); }",
        "fn hidden() { let _ = super::B::q; }",
    ] {
        let found = untested(&namesakes(&format!("{hidden} assert_eq!(super::q(), 1);")));
        assert!(found.contains(&"B::q".to_string()), "{hidden}: {found:?}");
    }
    let found = untested(&namesakes(
        "fn hidden() -> u8 { super::q() } assert_eq!(super::B(1).q(), 1);",
    ));
    assert!(found.contains(&"q".to_string()), "{found:?}");
    let called = "fn hidden() -> u8 { super::B(1).q() } assert_eq!(super::q() + hidden(), 2);";
    assert!(untested(&namesakes(called))
        .iter()
        .all(|f| !f.ends_with('q')));
}

/// A name a macro spells, or one behind a type, may mean either.
#[test]
fn what_cannot_say_which_it_runs_tests_both() {
    for body in [
        "check!(q, B);",
        "assert_eq!(super::B::q(&super::B(1)), 1);",
        "assert_eq!(<super::B>::q(&super::B(1)), 1);",
        "let f = <super::B>::q; assert_eq!(f(&super::B(1)), 1);",
    ] {
        let found = untested(&namesakes(body));
        let namesakes: Vec<&String> = found.iter().filter(|f| f.ends_with('q')).collect();
        assert!(namesakes.is_empty(), "{body}: {found:?}");
    }
}

/// A method of `impl dyn Tr` is a method too, though no type path names its
/// owner.
#[test]
fn a_method_of_a_trait_object_is_told_from_a_free_function() {
    let code = |body: &str| {
        format!(
            "pub trait Tr {{}}\npub struct S;\nimpl Tr for S {{}}\n\
             impl dyn Tr {{ pub fn q(&self) -> u8 {{ 1 }} }}\npub fn q() -> u8 {{ 2 }}\n\
             fn main() {{ let x: &dyn Tr = &S; let _ = x.q() + q(); }}\n\
             #[cfg(test)]\nmod tests {{\n    #[test]\n    fn unit() {{ {body} }}\n}}\n"
        )
    };
    let free = untested(&code("assert_eq!(super::q(), 2);"));
    assert!(free.iter().any(|f| f.ends_with("::q")), "{free:?}");
    assert!(!free.contains(&"q".to_string()), "{free:?}");
    let method = untested(&code(
        "let x: &dyn super::Tr = &super::S; assert_eq!(x.q(), 1);",
    ));
    assert!(method.contains(&"q".to_string()), "{method:?}");
    assert!(!method.iter().any(|f| f.ends_with("::q")), "{method:?}");
}

/// An associated function without `self` is no method: a method call does
/// not run it, nor what it calls, and production calling only the method
/// calls not it.
#[test]
fn a_method_call_does_not_reach_an_associated_function() {
    let code = |main: &str| {
        format!(
            "pub struct B(pub u8);\nimpl B {{ pub fn q(&self) -> u8 {{ self.0 }} }}\n\
             pub struct C;\nimpl C {{ pub fn q() -> u8 {{ leaf() }} }}\nfn leaf() -> u8 {{ 1 }}\n\
             fn main() {{ {main} }}\n\
             #[cfg(test)]\nmod tests {{\n    #[test]\n    fn unit() {{ assert_eq!(super::B(1).q(), 1); }}\n}}\n"
        )
    };
    let both = untested(&code("let _ = B(1).q() + C::q();"));
    assert!(both.contains(&"C::q".to_string()), "{both:?}");
    assert!(both.contains(&"leaf".to_string()), "{both:?}");
    let method_only = untested(&code("let _ = B(1).q();"));
    assert!(
        !method_only.contains(&"C::q".to_string()),
        "{method_only:?}"
    );
}

/// A free function called under another name is still called as a free
/// function: the alias keeps the kind of the call.
#[test]
fn a_call_through_an_alias_keeps_its_kind() {
    for body in [
        "use super::q as free; assert_eq!(free(), 1);",
        "use crate::q as free; let x = free(); assert_eq!(x, 1);",
    ] {
        let found = untested(&namesakes(body));
        assert!(found.contains(&"B::q".to_string()), "{body}: {found:?}");
        assert!(!found.contains(&"q".to_string()), "{body}: {found:?}");
    }
    let through_helper = namesakes("assert_eq!(super::via(), 1);")
        .replace(
            "fn main()",
            "fn via() -> u8 { use crate::q as free; free() }\nfn main()",
        )
        .replace("+ helper();", "+ helper() + via();");
    let found = untested(&through_helper);
    assert!(found.contains(&"B::q".to_string()), "{found:?}");
    assert!(!found.contains(&"q".to_string()), "{found:?}");
}

/// Whether a qualifier is a module decides whether `x::q()` is a free call:
/// a name that is also a type may be either, whatever its case, and a module
/// is one whatever its case.
#[test]
fn a_qualifier_is_a_module_only_if_nothing_else_has_its_name() {
    let lower_type = "#[allow(non_camel_case_types)] pub struct b(pub u8);\n\
         impl b { pub fn q(&self) -> u8 { self.0 } }\nmod m { pub mod b {} }\n\
         pub fn q() -> u8 { 1 }\nfn main() { let _ = b(1).q() + q(); }\n\
         #[cfg(test)]\nmod tests {\n    #[test]\n    fn unit() { let x = super::b::q(&super::b(1)); assert_eq!(x, 1); }\n}\n";
    let found = untested(lower_type);
    assert!(!found.iter().any(|f| f.ends_with('q')), "{found:?}");
    let upper_module = "pub struct B(pub u8);\nimpl B { pub fn q(&self) -> u8 { self.0 } }\n\
         #[allow(non_snake_case)] pub mod M { pub fn q() -> u8 { 1 } }\n\
         fn main() { let _ = B(1).q() + M::q(); }\n\
         #[cfg(test)]\nmod tests {\n    #[test]\n    fn unit() { let x = super::M::q(); assert_eq!(x, 1); }\n}\n";
    let found = untested(upper_module);
    assert!(found.contains(&"B::q".to_string()), "{found:?}");
    let lower_alias = "pub struct B(pub u8);\nimpl B { pub fn q(&self) -> u8 { self.0 } }\n\
         #[allow(non_camel_case_types)] pub type bb = B;\nmod m { pub mod bb {} }\n\
         pub fn q() -> u8 { 1 }\nfn main() { let _ = B(1).q() + q(); }\n\
         #[cfg(test)]\nmod tests {\n    #[test]\n    fn unit() { assert_eq!(super::bb::q(&super::B(1)), 1); assert_eq!(super::q(), 1); }\n}\n";
    let found = untested(lower_alias);
    assert!(!found.iter().any(|f| f.ends_with('q')), "{found:?}");
}

/// `use Shape::*` names `Shape` like a module, but it is an enum: what is
/// called through it is its own.
#[test]
fn an_enum_whose_variants_are_imported_is_no_module() {
    let code = "pub enum Shape { Dot }\nuse Shape::*;\nimpl Shape { pub fn q(&self) -> u8 { 1 } }\n\
        pub fn q() -> u8 { 2 }\nfn main() { let _ = Dot.q() + q(); }\n#[cfg(test)]\nmod tests {\n    \
        use super::*;\n    #[test]\n    fn unit() { assert_eq!(Shape::q(&Dot), 1); assert_eq!(super::q(), 2); }\n}\n";
    let found = untested(code);
    assert!(!found.iter().any(|f| f.ends_with('q')), "{found:?}");
}

/// `use B as Alias` makes `Alias` a type: a call through it may be the
/// type's method, in a test and in production alike (#89 R3-02).
#[test]
fn a_type_imported_under_another_name_is_no_module() {
    let type_and_method = "pub struct B(pub u8);\nimpl B { pub fn q(&self) -> u8 { self.0 } }\n";
    for import in ["use B as Alias;", "use crate::B as Alias;"] {
        let tested = format!(
            "{type_and_method}fn main() {{ let _ = B(1).q(); }}\n{import}\n\
             #[cfg(test)]\nmod tests {{\n    use super::*;\n    #[test]\n    \
             fn unit() {{ let x = Alias::q(&B(1)); assert_eq!(x, 1); }}\n}}\n"
        );
        assert!(untested(&tested).is_empty(), "{import}");
        let production = format!(
            "{type_and_method}pub fn other() -> u8 {{ 1 }}\nfn main() {{ let _ = Alias::q(&B(1)) + other(); }}\n{import}\n\
             #[cfg(test)]\nmod tests {{\n    #[test]\n    fn unit() {{ assert_eq!(super::other(), 1); }}\n}}\n"
        );
        assert_eq!(untested(&production), ["B::q"], "{import}");
    }
}
