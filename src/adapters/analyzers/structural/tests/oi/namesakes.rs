use super::*;

/// `files` forwards and backwards, so a test can assert the verdict is the
/// same both ways — the walk order used to decide which same-named
/// definition won. Two orders suffice: the rule under test is an `any` and a
/// sort, neither of which can see order at all.
fn both_orders<'a>(files: &[(&'a str, &'a str)]) -> Vec<Vec<(&'a str, &'a str)>> {
    let mut forward = files.to_vec();
    let mut orders = vec![forward.clone()];
    forward.reverse();
    orders.push(forward);
    orders
}

#[test]
fn an_impl_next_to_its_own_type_is_not_orphaned_by_a_namesake_elsewhere() {
    // Two top-level types named `Thing`; the impl sits with its own. Keying
    // definitions by bare name let whichever file was read last decide, so
    // the same workspace was clean on one machine and flagged on another.
    let files = [
        ("a/src/lib.rs", "pub enum Thing { A }"),
        (
            "b/src/lib.rs",
            "pub enum Thing { B } impl Thing { pub fn f(&self) {} }",
        ),
    ];
    for order in both_orders(&files) {
        let w = detect_multi(&order);
        assert!(w.is_empty(), "{order:?}: {w:?}");
    }
}

#[test]
fn an_impl_far_from_every_namesake_is_orphaned_in_both_orders() {
    // No definition shares the impl's module, so whichever one it means, the
    // impl is orphaned. Which one it means is not knowable by bare name, so
    // the finding names every candidate rather than guess — the same text in
    // both orders.
    let files = [
        ("src/lib.rs", "mod a;\nmod b;\nmod c;"),
        ("src/a.rs", "pub struct Thing;"),
        ("src/c.rs", "pub struct Thing;"),
        ("src/b.rs", "impl Thing { pub fn f(&self) {} }"),
    ];
    for order in both_orders(&files) {
        let w = detect_multi(&order);
        assert_eq!(w.len(), 1, "{order:?}: {w:?}");
        assert!(
            matches!(&w[0].kind, StructuralWarningKind::OrphanedImpl { defining_file } if defining_file == "src/a.rs or src/c.rs"),
            "{order:?}: {w:?}"
        );
    }
}

#[test]
fn a_test_only_type_does_not_vouch_for_a_production_impl() {
    // `#[cfg(test)] struct Thing` does not exist in a production build, so it
    // cannot be what a production `impl Thing` means. Counting it hid a real
    // orphaned impl behind a test fixture of the same name.
    let w = detect_multi(&[
        ("a.rs", "#[cfg(test)] struct Thing;"),
        ("b.rs", "pub struct Thing;"),
        ("a/impls.rs", "impl Thing { fn f(&self) {} }"),
    ]);
    assert_eq!(w.len(), 1, "{w:?}");
}

const IMPLS_THROUGH_A_CRATE_PATH: &[&[(&str, &str)]] = &[
    &[
        ("src/a.rs", "pub struct Thing;"),
        ("src/b.rs", "pub struct Thing;"),
        ("src/a/impls.rs", "impl crate::b::Thing { fn f(&self) {} }"),
    ],
    &[
        ("x/src/a.rs", "pub struct Thing;"),
        ("x/src/b.rs", "pub struct Thing;"),
        ("b/src/lib.rs", "pub struct Thing;"),
        (
            "x/src/a/impls.rs",
            "impl crate::b::Thing { fn f(&self) {} }",
        ),
    ],
];

#[test]
fn an_impl_through_a_crate_path_is_judged_by_bare_name_known_limit() {
    // `impl crate::b::Thing` in `a/impls.rs` means the `Thing` in `b`, but
    // which file holds module `b`'s `Thing` is a resolution question: a
    // re-export (`pub use crate::a::Thing` inside `b.rs`) or `#[path]` breaks
    // "file `b.rs` = module `b`". Narrowing by the path reported correct
    // impls as orphaned, so the namesake in `a` answers for it — a missed
    // finding until module paths are resolved (#60). The same holds in a
    // workspace, where the top-level directory `b/` may be another crate.
    assert_no_oi(IMPLS_THROUGH_A_CRATE_PATH);
}

#[test]
fn a_re_export_does_not_make_an_impl_orphaned() {
    // `b.rs` re-exports `a`'s `Thing` and holds an unrelated `Thing` of its
    // own in a nested module; `impl crate::b::Thing` means `a`'s. Reading
    // the path as "the file `b.rs`" reported it orphaned.
    let w = detect_multi(&[
        ("src/a.rs", "pub struct Thing;"),
        (
            "src/b.rs",
            "pub use crate::a::Thing;\nmod inner { pub struct Thing; }",
        ),
        ("src/a/impls.rs", "impl crate::b::Thing { fn f(&self) {} }"),
    ]);
    assert!(w.is_empty(), "{w:?}");
}

#[test]
fn an_impl_through_a_crate_root_path_is_not_narrowed_known_limit() {
    // `impl crate::Thing` names the crate root, which OI has no module for;
    // the namesake next to the impl answers for it. A missed finding.
    let w = detect_multi(&[
        ("src/lib.rs", "pub struct Thing;"),
        (
            "src/a.rs",
            "pub struct Thing; impl crate::Thing { fn f(&self) {} }",
        ),
    ]);
    assert!(w.is_empty(), "{w:?}");
}
