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
