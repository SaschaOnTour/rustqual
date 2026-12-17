use super::*;

#[test]
fn a_trait_name_defined_twice_is_not_judged_by_the_wrong_definition() {
    // Two private `Service` traits; only the first has an implementor. Impls
    // are counted by bare trait name, so which trait an impl belongs to is
    // not knowable, and the last definition read used to take the finding —
    // on a trait that has no implementor at all. Undecidable means no
    // finding; the single-impl `Service` in `a` is then a missed one, the
    // safe direction.
    let files = [
        (
            "a.rs",
            "trait Service { fn run(&self); } struct A; impl Service for A { fn run(&self) {} }",
        ),
        ("b.rs", "trait Service { fn run(&self); }"),
    ];
    for order in [files.to_vec(), files.iter().rev().cloned().collect()] {
        let w = detect_files(&order);
        assert!(w.is_empty(), "{order:?}: {w:?}");
    }
}

#[test]
fn an_impl_of_a_foreign_trait_is_not_counted_for_a_local_namesake() {
    // `impl std::fmt::Display for S` implements the std trait, not the
    // private local `Display` — which has no implementor at all. Counting
    // impls by bare trait name reported the local trait as single-impl. An
    // impl whose trait may be foreign — a path that does not start at
    // `crate`/`self`/`super`, or a bare name a non-local `use` brings in —
    // makes the name undecidable.
    let cases: [&[(&str, &str)]; 2] = [
        &[(
            "lib.rs",
            "mod a { trait Display { fn f(&self); } }\nstruct S;\n\
             impl std::fmt::Display for S { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { Ok(()) } }",
        )],
        &[
            ("a.rs", "trait Display { fn f(&self); }"),
            (
                "b.rs",
                "use std::fmt::Display;\nstruct S;\n\
                 impl Display for S { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { Ok(()) } }",
            ),
        ],
    ];
    assert_no_sit(&cases);
}

#[test]
fn a_test_only_trait_does_not_mask_a_production_single_impl() {
    // `#[cfg(test)] trait Service` does not exist in a production build, so
    // it is no second `Service` for the ambiguity rule to trip over.
    let w = detect_files(&[
        (
            "a.rs",
            "trait Service { fn run(&self); } struct A; impl Service for A { fn run(&self) {} }",
        ),
        ("b.rs", "#[cfg(test)] trait Service { fn run(&self); }"),
    ]);
    assert_eq!(w.len(), 1, "{w:?}");
}

#[test]
fn single_impl_findings_come_out_in_a_fixed_order() {
    // Traits sat in a `HashMap`, so two findings came out in either order
    // from run to run — the same input, a different JSON.
    let source = "trait Beta { fn b(&self); } struct B; impl Beta for B { fn b(&self) {} }\n\
                  trait Alpha { fn a(&self); } struct A; impl Alpha for A { fn a(&self) {} }";
    for _ in 0..20 {
        let names: Vec<String> = detect_from(source).into_iter().map(|w| w.name).collect();
        assert_eq!(names, ["Alpha", "Beta"]);
    }
}

#[test]
fn a_prelude_trait_or_a_later_foreign_glob_is_not_counted_for_a_local_namesake() {
    // `impl Default for S` implements the prelude's `Default` without any
    // import; and a foreign glob counts wherever it sits in a group.
    let cases: [&[(&str, &str)]; 2] = [
        &[
            ("a.rs", "trait Default { fn d(&self); }"),
            (
                "b.rs",
                "struct S;\nimpl Default for S { fn default() -> Self { S } }",
            ),
        ],
        &[
            ("a.rs", "trait Display { fn f(&self); }"),
            (
                "b.rs",
                "mod local {}\nuse {crate::local::*, std::fmt::*};\nstruct S;\n\
                 impl Display for S { fn fmt(&self, f: &mut Formatter) -> Result { Ok(()) } }",
            ),
        ],
    ];
    assert_no_sit(&cases);
}

#[test]
fn a_renamed_foreign_import_brings_in_only_its_alias() {
    // After `use std::fmt::Display as StdDisplay` the bare name `Display` is
    // still the local trait, so its single local impl is a finding.
    let w = detect_files(&[(
        "a.rs",
        "use std::fmt::Display as StdDisplay;\ntrait Display { fn f(&self); }\n\
         struct A;\nimpl Display for A { fn f(&self) {} }",
    )]);
    assert_eq!(w.len(), 1, "{w:?}");
}

#[test]
fn a_local_module_import_reads_as_possibly_foreign_known_limit() {
    // `use local::Service` may name a module of this crate or a crate called
    // `local`; bare names cannot tell. It counts as possibly foreign, so the
    // single-impl `Service` is not reported — a missed finding.
    let w = detect_files(&[(
        "a.rs",
        "mod local { pub trait Service { fn run(&self); } }\nuse local::Service;\n\
         struct A;\nimpl Service for A { fn run(&self) {} }",
    )]);
    assert!(w.is_empty(), "{w:?}");
}

#[test]
fn a_foreign_trait_reached_through_a_local_re_export_is_not_counted() {
    // `facade` re-exports `std::fmt::Display`; `impl crate::facade::Display`
    // and a bare `Display` imported through the facade both implement the std
    // trait. A local-looking path is no proof of a local trait: any `use` in
    // the workspace binding the name from another crate makes it undecidable.
    let cases: [&[(&str, &str)]; 2] = [
        &[
            ("facade.rs", "pub use std::fmt::Display;"),
            (
                "lib.rs",
                "mod a { trait Display { fn f(&self); } }\nstruct S;\n\
                 impl crate::facade::Display for S { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { Ok(()) } }",
            ),
        ],
        &[
            ("facade.rs", "pub use std::fmt::Display;"),
            ("a.rs", "trait Display { fn f(&self); }"),
            (
                "b.rs",
                "use crate::facade::Display;\nstruct S;\n\
                 impl Display for S { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { Ok(()) } }",
            ),
        ],
    ];
    assert_no_sit(&cases);
}

#[test]
fn an_auto_trait_impl_is_not_counted_for_a_local_namesake() {
    let w = detect_files(&[
        ("a.rs", "trait Send { fn s(&self); }"),
        ("b.rs", "struct S;\nunsafe impl Send for S {}"),
    ]);
    assert!(w.is_empty(), "{w:?}");
}
