use super::*;

/// Ways a foreign trait reaches a bare-looking name — each reported a local,
/// unimplemented trait of that name as single-impl. SIT now counts an impl
/// only where it certainly means the private trait: in the trait's own module
/// subtree, through a bare or `self`/`super` path, not a prelude name, with
/// no `use` or glob in its file that could bring the name in from elsewhere.
const FOREIGN_BY_ANOTHER_ROUTE: &[&[(&str, &str)]] = &[
    // A glob re-export in another file, imported by name.
    &[
        ("src/lib.rs", "mod prelude;\nmod a;\nuse crate::prelude::Display;\nstruct S;\n\
          impl Display for S { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { Ok(()) } }"),
        ("src/prelude.rs", "pub use std::fmt::*;"),
        ("src/a.rs", "trait Display { fn f(&self); }"),
    ],
    // A module re-exported, the trait reached through it.
    &[
        ("src/lib.rs", "mod facade;\nmod a;\nstruct S;\n\
          impl crate::facade::fmt::Display for S { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { Ok(()) } }"),
        ("src/facade.rs", "pub use std::fmt;"),
        ("src/a.rs", "trait Display { fn f(&self); }"),
    ],
    // The 2024 prelude.
    &[
        ("src/lib.rs", "mod a;\nstruct S;\nimpl Future for S { type Output = (); fn poll(self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<()> { std::task::Poll::Ready(()) } }"),
        ("src/a.rs", "trait Future { fn f(&self); }"),
    ],
];

#[test]
fn a_foreign_trait_by_any_route_is_not_counted_for_a_local_namesake() {
    assert_no_sit(FOREIGN_BY_ANOTHER_ROUTE);
}

#[test]
fn a_single_impl_next_to_its_trait_is_still_found() {
    // The one shape that is certain: trait and impl in one file, the trait
    // named bare, nothing in the file importing that name from elsewhere.
    let w = detect_files(&[(
        "src/lib.rs",
        "trait Service { fn run(&self); }\nstruct A;\nimpl Service for A { fn run(&self) {} }",
    )]);
    assert_eq!(w.len(), 1, "{w:?}");
}

#[test]
fn an_impl_through_self_super_or_a_cfg_is_not_certain() {
    // `self::facade::Display` reaches a re-exported std trait; `super::` can
    // do the same through a parent's re-export; and an impl under any `cfg`
    // may not exist at all — rustqual evaluates no cfg. Each reported a
    // private trait nobody implements as single-impl.
    let cases: [&[(&str, &str)]; 3] = [
        &[
            ("src/lib.rs", "mod facade;\ntrait Display { fn f(&self); }\nstruct S;\n\
              impl self::facade::Display for S { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { Ok(()) } }"),
            ("src/facade.rs", "pub use std::fmt::Display;"),
        ],
        &[
            ("src/lib.rs", "mod facade;\ntrait Display { fn f(&self); }\nmod inner { use self::super::facade::Display;\nstruct S;\n\
              impl Display for S { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { Ok(()) } } }"),
            ("src/facade.rs", "pub use std::fmt::Display;"),
        ],
        &[(
            "src/lib.rs",
            "trait Service { fn run(&self); }\nstruct S;\n#[cfg(any())]\nimpl Service for S { fn run(&self) {} }",
        )],
    ];
    assert_no_sit(&cases);
}

#[test]
fn a_single_impl_in_a_child_module_is_not_certain_known_limit() {
    // `impl super::Service for A` in a child means the parent's trait here —
    // but `super::` could equally reach a re-export in the parent, so it is
    // not counted. A missed finding until names are resolved (#60).
    let w = detect_files(&[(
        "src/lib.rs",
        "trait Service { fn run(&self); }\nmod inner { struct A; impl super::Service for A { fn run(&self) {} } }",
    )]);
    assert!(w.is_empty(), "{w:?}");
}

/// A trait with one impl, each time behind a different way of gating its code.
const BEHIND_A_CFG: &[&[(&str, &str)]] = &[
    &[(
        "src/lib.rs",
        "#![cfg(any())]\ntrait Service { fn run(&self); }\nstruct S;\nimpl Service for S { fn run(&self) {} }",
    )],
    &[
        ("src/lib.rs", "#[cfg(any())]\nmod m;"),
        (
            "src/m.rs",
            "trait Service { fn run(&self); }\nstruct S;\nimpl Service for S { fn run(&self) {} }",
        ),
    ],
    // Through `#[path]`, and through a gated inline ancestor: the module
    // tree knows which file a gated `mod` pulls in, a name match did not.
    &[
        ("src/lib.rs", "#[cfg(any())]\n#[path = \"optional.rs\"]\nmod gated;"),
        (
            "src/optional.rs",
            "trait Service { fn run(&self); }\nstruct S;\nimpl Service for S { fn run(&self) {} }",
        ),
    ],
    &[
        ("src/lib.rs", "#[cfg(any())]\nmod r#type;"),
        (
            "src/type.rs",
            "trait Service { fn run(&self); }\nstruct S;\nimpl Service for S { fn run(&self) {} }",
        ),
    ],
    &[
        ("src/lib.rs", "#[cfg(any())]\nmod outer { mod child; }"),
        (
            "src/outer/child.rs",
            "trait Service { fn run(&self); }\nstruct S;\nimpl Service for S { fn run(&self) {} }",
        ),
    ],];

#[test]
fn code_behind_a_file_or_module_cfg_is_not_certain() {
    // rustqual evaluates no cfg: a trait under `#![cfg(any())]`, or in a file
    // a `#[cfg(any())] mod m;` pulls in, may not exist at all.
    assert_no_sit(BEHIND_A_CFG);
}

#[test]
fn a_gated_module_name_in_one_crate_does_not_gate_another_crate() {
    // `#[cfg(any())] mod worker;` in crate `a` says nothing about `b`'s
    // `worker.rs`; matching gated modules by name let it withhold `b`'s
    // finding.
    let w = detect_files(&[
        ("a/src/lib.rs", "#[cfg(any())]\nmod worker;"),
        ("b/src/lib.rs", "mod worker;"),
        (
            "b/src/worker.rs",
            "trait Service { fn run(&self); }\nstruct S;\nimpl Service for S { fn run(&self) {} }",
        ),
    ]);
    assert_eq!(w.len(), 1, "{w:?}");
}
