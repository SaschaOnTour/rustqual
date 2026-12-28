//! A method calling another through `self`, whatever arguments the impl's
//! type carries, and whether a function takes `self` at all.

use super::*;

/// The same in a generic impl: the methods are kept under the type's name,
/// `self` is of `Engine<T>`. Without its arguments the call went unseen, and
/// two methods mixing logic with calls to each other were no violations.
#[test]
fn test_self_method_call_in_a_generic_impl_is_own_call() {
    let code = r#"
        struct Engine<T>(T);
        impl<T> Engine<T> {
            fn process(&self) -> i32 { 42 }
            fn run(&self) {
                self.process();
            }
            fn first(&self, x: u8) -> u8 { if x > 1 { self.second(x - 1) } else { x } }
            fn second(&self, x: u8) -> u8 { if x > 2 { self.first(x - 1) } else { x } }
        }
    "#;
    let results = parse_and_analyze(code);
    let class = |name: &str| {
        results
            .iter()
            .find(|f| f.name == name)
            .unwrap()
            .classification
            .clone()
    };
    assert!(
        matches!(class("run"), Classification::Integration),
        "{:?}",
        class("run")
    );
    assert!(
        matches!(class("first"), Classification::Violation { .. }),
        "{:?}",
        class("first")
    );
    assert!(
        matches!(class("second"), Classification::Violation { .. }),
        "{:?}",
        class("second")
    );
}

/// `run`, calling `process` through `self`.
const PROCESS_AND_RUN: &str = "fn process(&self) -> i32 { 42 } fn run(&self) { self.process(); }";

/// How `run` is classified in `{decl} {head} { body }`.
fn run_class(decl: &str, head: &str, body: &str) -> String {
    let code = format!("{decl}\n{head} {{ {body} }}");
    let results = parse_and_analyze(&code);
    let run = results.iter().find(|f| f.name == "run").unwrap();
    format!("{:?}", run.classification)
}

/// A type with arguments, lifetimes or concrete ones, an impl of a trait
/// among them: `self.f()` is classified as for the same type without them.
/// The methods are kept under the bare name, `self` used to be asked with
/// its arguments.
#[test]
fn self_calls_are_seen_whatever_the_types_arguments() {
    let shapes = [
        (
            "struct P<'a>(&'a u8);",
            "impl<'a> P<'a>",
            "struct P(u8);",
            "impl P",
        ),
        ("struct P<T>(T);", "impl P<u8>", "struct P(u8);", "impl P"),
        (
            "struct P<'a>(&'a u8);",
            "impl P<'_>",
            "struct P(u8);",
            "impl P",
        ),
    ];
    let class_of = |decl: &str, head: &str| run_class(decl, head, PROCESS_AND_RUN);
    for (generic_decl, generic_head, plain_decl, plain_head) in shapes {
        let generic = class_of(generic_decl, generic_head);
        assert_eq!(generic, class_of(plain_decl, plain_head), "{generic_head}");
        assert!(
            generic.starts_with("Integration"),
            "{generic_head}: {generic}"
        );
    }
}

/// In a trait impl a method only the trait gives stays no own call, with
/// arguments as without: the exclusion of trait-only methods still holds.
#[test]
fn a_trait_only_method_stays_no_own_call_in_a_generic_trait_impl() {
    let traited =
        |decl: &str| format!("trait Tr {{ fn process(&self) -> i32; fn run(&self); }}\n{decl}");
    let generic = run_class(
        &traited("struct P<T>(T);"),
        "impl<T> Tr for P<T>",
        PROCESS_AND_RUN,
    );
    let plain = run_class(&traited("struct P(u8);"), "impl Tr for P", PROCESS_AND_RUN);
    assert_eq!(generic, plain);
}

/// Only what takes `self` can be called as a method: free functions and
/// associated functions do not, methods and trait methods with `self` do.
#[test]
fn a_function_says_whether_it_takes_self() {
    let code = r#"
        fn free() {}
        struct S;
        impl S {
            fn method(&self) {}
            fn owned(self) {}
            fn assoc() {}
        }
        trait T {
            fn provided(&self) {}
            fn constructor() -> u8 { 1 }
        }
    "#;
    let results = parse_and_analyze(code);
    let takes_self = |name: &str| {
        results
            .iter()
            .find(|f| f.name == name)
            .unwrap()
            .has_receiver
    };
    assert!(!takes_self("free"));
    assert!(takes_self("method"));
    assert!(takes_self("owned"));
    assert!(!takes_self("assoc"));
    assert!(takes_self("provided"));
    assert!(!takes_self("constructor"));
}

/// A trivial getter stays no own call in a generic impl as without one:
/// asking the method table by the bare name must not make it one.
#[test]
fn a_trivial_getter_stays_no_own_call_in_a_generic_impl() {
    let body = "fn get(&self) -> &u8 { &self.0 } fn run(&self, x: u8) { if x > 0 { self.get(); } }";
    let class_of = |decl: &str, head: &str| run_class(decl, head, body);
    let generic = class_of("struct G<T>(u8, T);", "impl<T> G<T>");
    assert_eq!(generic, class_of("struct G(u8);", "impl G"));
    assert!(generic.starts_with("Operation"), "{generic}");
}

/// The own calls `run` makes, before any reclassification.
fn own_calls_of_run(code: &str) -> Vec<String> {
    let results = parse_and_analyze_with_config(code, &Config::default());
    let run = results.iter().find(|f| f.name == "run").unwrap();
    run.own_calls.clone()
}

/// `self.process()` in `impl G<String>` cannot reach a `process` only
/// `impl G<u8>` has (only through a `Deref`, to something else): it is no
/// own call. One that `impl<T> G<T>` gives every `G` is, and one of
/// `impl G<String>` itself.
#[test]
fn a_method_of_another_specialisation_is_no_own_call() {
    let run = "impl G<String> { fn run(&self) { self.process(); } }";
    let with = |head: &str| {
        own_calls_of_run(&format!(
            "struct G<T>(T);\n{head} {{ fn process(&self, x: u8) -> u8 {{ if x > 1 {{ x }} else {{ 0 }} }} }}\n{run}"
        ))
    };
    assert!(with("impl G<u8>").is_empty());
    assert_eq!(with("impl<T> G<T>"), [".process()"]);
    assert_eq!(with("impl G<String>"), [".process()"]);
    assert_eq!(with("impl<'a, T: Clone> G<T>"), [".process()"]);
}

/// `self.process()` reaches no function without `self`: an associated
/// `process(x)` of the same type is no own call.
#[test]
fn a_self_call_does_not_reach_an_associated_function() {
    let code = "struct G;\nimpl G { fn process(x: u8) -> u8 { if x > 1 { x } else { 0 } } \
                fn run(&self) { self.process(); } }";
    assert!(own_calls_of_run(code).is_empty());
}

/// A call naming the type's arguments (`G::<u16>::f()`) keeps them: it is
/// spelled as the function's qualified name, so the graph and the safe-target
/// reclassification find that very `f`, not the caller's own.
#[test]
fn a_call_with_type_arguments_keeps_them() {
    let code = "struct G<T>(T);\n\
                impl G<u16> { fn f() -> u8 { 1 } }\n\
                impl G<u8> { fn run(&self) { G::<u16>::f(); Self::g(); } fn g() {} }";
    assert_eq!(own_calls_of_run(code), ["G<u16>::f", "Self::g"]);
}

/// A call naming the type's arguments is a call of a safe target where the
/// same call without them is: `D::<u8>::mk()` of an `impl D` (its default
/// argument) as `D::mk()`.
#[test]
fn a_call_with_type_arguments_is_safe_where_it_is_without() {
    let code = "struct D<T = u8>(T);\nimpl D { fn mk() -> u8 { 1 } }\n\
                fn run(b: bool) -> u8 { if b { D::<u8>::mk() } else { 0 } }";
    let results = parse_and_analyze(code);
    let run = results.iter().find(|f| f.name == "run").unwrap();
    let class = format!("{:?}", run.classification);
    assert!(class.starts_with("Operation"), "{class}");
}
