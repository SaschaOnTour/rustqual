use super::*;

#[test]
fn an_unconsumed_variant_import_keeps_nothing_alive() {
    // `use Shape::*` is exposure like any other `use`. Recording its prefix
    // as a reference kept the enum alive with no variant ever used.
    let found =
        names("mod inner { pub enum Shape { Circle, Square } }\nuse inner::Shape::*;\nfn f() {}");
    assert_eq!(found, vec!["Shape"]);
}

#[test]
fn a_consumed_variant_keeps_its_enum_alive() {
    let cases = [
        "mod inner { pub enum Shape { Circle, Square } }\nuse inner::Shape::*;\nfn f() -> u8 { let _ = Circle; 1 }",
        "mod inner { pub enum Shape { Circle, Square } }\nuse inner::Shape::{Circle, Square};\nfn f() { let _ = (Circle, Square); }",
        "mod inner { pub enum Shape { Circle, Square } }\nuse inner::Shape::Circle as C;\nfn f() { let _ = C; }",
        // `Enum::{self as X}` renames the enum, not a module.
        "mod inner { pub enum Shape { Circle, Square } }\nuse inner::Shape::{self as Form};\nfn f() { let _ = Form::Circle; }",
        // A glob or a member through a renamed enum: the parent of the leaf is
        // the alias, and the enum lookup has to see through it.
        "mod inner { pub enum Shape { Circle, Square } }\nuse inner::Shape as Form;\nuse Form::*;\nfn f() { let _ = Circle; }",
        "mod inner { pub enum Shape { Circle, Square } }\nuse inner::Shape as Form;\nuse Form::Circle;\nfn f() { let _ = Circle; }",
        // The alias resolves transitively, and composes with a renamed member.
        "mod inner { pub enum Shape { Circle, Square } }\nuse inner::Shape as A;\nuse A as B;\nuse B::*;\nfn f() { let _ = Circle; }",
        "mod inner { pub enum Shape { Circle, Square } }\nuse inner::Shape as Form;\nuse Form::Circle as C;\nfn f() { let _ = C; }",
    ];
    for code in cases {
        assert!(names(code).is_empty(), "{code}");
    }
}

#[test]
fn a_module_segment_in_a_use_does_not_vouch_for_a_same_named_type() {
    // The `Shape` in the path is a module; the struct `Shape` has no user. A
    // prefix recorded as a bare name conflated the two and hid the finding.
    let found = names(
        "struct Shape;\nmod inner { pub mod Shape { pub fn foo() {} } }\nuse inner::Shape::foo;\nfn main() { foo(); }",
    );
    assert_eq!(found, vec!["Shape"]);
}

#[test]
fn a_same_named_variant_of_another_enum_does_not_vouch_for_an_unused_one() {
    // `Kind::Other` is declared and used; `Shape::Other` exists too and only
    // the import names `Shape`. A variant's own declaration is not a
    // reference, so the implication (Other → Shape) must not fire off `Kind`'s
    // declaration of its own `Other`.
    let found = names(
        "mod inner { pub enum Shape { Circle, Other } }\nuse inner::Shape::*;\n\
         pub enum Kind { Some, Other }\nfn f(_: Kind) {}",
    );
    assert_eq!(found, vec!["Shape"]);
}

#[test]
fn an_unconsumed_glob_through_a_renamed_enum_keeps_nothing_alive() {
    // The alias is resolved for the lookup, not counted as consumption: with
    // no variant used, the renamed enum is as dead as a plainly named one.
    let found = names(
        "mod inner { pub enum Shape { Circle, Square } }\nuse inner::Shape as Form;\nuse Form::*;\nfn f() {}",
    );
    assert_eq!(found, vec!["Shape"]);
}

#[test]
fn a_variant_reached_through_a_test_alias_is_test_only() {
    // Whichever context declares the alias, resolving it for the lookup must
    // not move the reference out of the context that made it: the enum is
    // test-only, never unused, and never production-used.
    let cases = [
        "mod inner { pub enum Shape { Circle } }\n#[cfg(test)]\nmod t { use super::inner::Shape as Form; use Form::*; fn t() { let _ = Circle; } }",
        "mod inner { pub enum Shape { Circle } }\nuse inner::Shape as Form;\n#[cfg(test)]\nmod t { use super::Form::*; fn t() { let _ = Circle; } }",
    ];
    for code in cases {
        let found = detect(code);
        let kinds: Vec<_> = found.iter().map(|w| (w.name.as_str(), w.kind)).collect();
        assert_eq!(kinds, vec![("Shape", DeadTypeKind::TestOnly)], "{code}");
    }
}

#[test]
fn a_variant_glob_resolves_across_files_in_either_order() {
    // The enum map is built over the whole walk and consulted afterwards, so
    // the file declaring the enum may come before or after the one importing
    // its variants.
    let root = "mod shapes;\nuse shapes::Shape::*;\npub fn f() -> u8 { let _ = Circle; 1 }";
    let shapes = "pub enum Shape { Circle, Square }";
    for files in [
        [("src/lib.rs", root), ("src/shapes.rs", shapes)],
        [("src/shapes.rs", shapes), ("src/lib.rs", root)],
    ] {
        let found = detect_files(&files, &[]);
        assert!(found.is_empty(), "{files:?}: {found:?}");
    }
}

#[test]
fn a_test_alias_does_not_resolve_a_production_import() {
    // Production has its own `Form`; only the test module says `Shape as
    // Form`. The production glob is resolved with production renames alone,
    // so it reaches `Form`, and `Shape` stays what rustc says it is: unused.
    let found = names(
        "pub enum Shape { Circle }\npub enum Form { Circle }\nuse Form::*;\nfn f() { let _ = Circle; }\n\
         #[cfg(test)]\nmod t { use super::Shape as Form; }",
    );
    assert_eq!(found, vec!["Shape"]);
}

#[test]
fn a_module_and_an_enum_sharing_name_and_member_pool_known_limit() {
    // `inner::Shape` is a module with a const `Red`; the enum `Shape { Red }`
    // is dead. By bare name the two are one, and the import's implication
    // (Red → Shape) keeps the enum alive. Telling them apart needs a resolver;
    // the limit errs toward a missed finding.
    let found = names(
        "pub enum Shape { Red }\nmod inner { pub mod Shape { pub const Red: u8 = 1; } }\n\
         use inner::Shape::Red;\nfn f() -> u8 { Red }",
    );
    assert!(found.is_empty(), "{found:?}");
}
