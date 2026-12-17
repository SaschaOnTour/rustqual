use super::*;

#[test]
fn a_type_that_only_carries_its_own_methods_is_reported() {
    // rustc reaches the same verdict ("never constructed"); a trait impl does
    // not keep a type alive either.
    let found = detect("struct Lonely; impl Lonely { fn m(&self) {} }");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].name, "Lonely");
}

#[test]
fn a_self_referencing_type_does_not_keep_itself_alive() {
    // `struct Node { next: Option<Box<Node>> }` named itself in its own body,
    // which counted as a use — so a linked list nobody builds stayed invisible.
    // rustc calls the same type never constructed.
    let found = detect("struct Node { next: Option<Box<Node>> }");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].name, "Node");
}

#[test]
fn a_referenced_recursive_type_is_still_alive() {
    // The counterpart: suppressing the self-reference must not blind the check
    // to a real user elsewhere.
    assert!(
        names("struct Node { next: Option<Box<Node>> }\nfn f(n: Node) { let _ = n; }").is_empty()
    );
}

#[test]
fn two_types_that_only_refer_to_each_other_are_both_reported() {
    // The self-reference case one step out: each name occurs, so a flat "is it
    // mentioned anywhere" set finds both in use and reports nothing. Neither is
    // reachable from code that is not itself a candidate.
    let found = names("struct A { b: B }\nstruct B { a: Option<Box<A>> }");
    assert_eq!(found.len(), 2, "{found:?}");
}

#[test]
fn a_cycle_of_three_types_is_reported() {
    // Cycle length is not a parameter: reachability marks what the roots reach,
    // so a ring of any size that no root enters stays unmarked.
    let found = names("struct A { b: B }\nstruct B { c: C }\nstruct C { a: Option<Box<A>> }");
    assert_eq!(found.len(), 3, "{found:?}");
}

#[test]
fn a_cycle_entered_from_production_stays_alive() {
    // The direction that matters: one entry point keeps the whole ring alive.
    let code = "struct A { b: B }\nstruct B { a: Option<Box<A>> }\nfn f(a: A) { let _ = a; }";
    assert!(names(code).is_empty(), "{:?}", detect(code));
}

#[test]
fn a_cycle_through_impl_methods_is_reported() {
    // How mutual references usually look in real code — not fields pointing at
    // each other, but methods converting between the two types. References made
    // inside an `impl` belong to the type the impl is for: if that type is dead,
    // so is everything only its methods name.
    let found = names(
        "struct A; struct B;\nimpl A { fn to_b(&self) -> B { B } }\n\
         impl B { fn to_a(&self) -> A { A } }",
    );
    assert_eq!(found.len(), 2, "{found:?}");
}

#[test]
fn a_cycle_through_trait_impls_is_reported() {
    // How the mutual-conversion shape is usually spelled. It takes a different
    // branch of the impl walk than an inherent impl does.
    let found = names(
        "struct A; struct B;\nimpl From<A> for B { fn from(a: A) -> B { B } }\n\
         impl From<B> for A { fn from(b: B) -> A { A } }",
    );
    assert_eq!(found.len(), 2, "{found:?}");
}

#[test]
fn a_cycle_across_files_is_reported() {
    // The owner map is keyed workspace-wide by bare name, and the value of
    // DRY-006 over rustc's own lint is exactly that it crosses file and crate
    // boundaries. A cycle that only holds together across two files must be
    // seen as one.
    let files = [
        ("src/a.rs", "pub struct A { b: crate::b::B }"),
        ("src/b.rs", "pub struct B { a: Option<Box<crate::a::A>> }"),
    ];
    let found = detect_files(&files, &[]);
    assert_eq!(found.len(), 2, "{found:?}");
}

#[test]
fn a_cycle_reached_only_from_tests_is_test_only() {
    // What a test-only entry point keeps alive is test-only too, all the way
    // down — reporting the reachable-from-tests part as "never used" would tell
    // the author to delete something the suite compiles against.
    let found = detect(
        "pub struct A { b: B }\npub struct B;\n#[cfg(test)]\n\
         mod tests { use super::A; fn t(a: A) { let _ = a; } }",
    );
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        found.iter().all(|w| w.kind == DeadTypeKind::TestOnly),
        "{found:?}"
    );
}

#[test]
fn a_cfg_test_member_of_a_live_type_yields_a_test_only_reference() {
    // A production-live owner hands its `#[cfg(test)]` references on as *test*
    // references. Handing them on as production hides the finding; dropping
    // them reports "never used" for something the suite compiles against.
    let found = detect(
        "pub struct Fixture;\npub struct Prod;\n\
         impl Prod { #[cfg(test)] fn helper(&self) -> Fixture { Fixture } }\n\
         fn main() { let _ = Prod; }",
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].name, "Fixture");
    assert_eq!(found[0].kind, DeadTypeKind::TestOnly);
}
