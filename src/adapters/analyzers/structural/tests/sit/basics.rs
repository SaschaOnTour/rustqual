use super::*;

#[test]
fn single_impl_trait_in_cfg_test_file_excluded() {
    // SIT must skip test code: a non-pub trait with one impl inside a
    // `#![cfg(test)]` file is a test mock, not a production over-abstraction.
    let w = detect_from(
        "#![cfg(test)]\ntrait Drawable { fn draw(&self); } struct Circle; impl Drawable for Circle { fn draw(&self) {} }",
    );
    assert!(
        w.is_empty(),
        "single-impl trait in a #![cfg(test)] file must be excluded: {} warning(s)",
        w.len()
    );
}

#[test]
fn test_single_impl_flagged() {
    let w = detect_from(
        "trait Drawable { fn draw(&self); } struct Circle; impl Drawable for Circle { fn draw(&self) {} }",
    );
    assert_eq!(w.len(), 1);
    assert!(matches!(
        w[0].kind,
        StructuralWarningKind::SingleImplTrait { .. }
    ));
    assert_eq!(w[0].name, "Drawable");
}

#[test]
fn test_multiple_impls_not_flagged() {
    let w = detect_from(
        "trait Drawable { fn draw(&self); } struct Circle; struct Square; impl Drawable for Circle { fn draw(&self) {} } impl Drawable for Square { fn draw(&self) {} }",
    );
    assert!(w.is_empty());
}

#[test]
fn test_pub_trait_excluded() {
    let w = detect_from(
        "pub trait Drawable { fn draw(&self); } struct Circle; impl Drawable for Circle { fn draw(&self) {} }",
    );
    assert!(w.is_empty());
}

#[test]
fn test_marker_trait_excluded() {
    let w = detect_from("trait Marker {} struct Circle; impl Marker for Circle {}");
    assert!(w.is_empty());
}

#[test]
fn test_zero_impls_not_flagged() {
    let w = detect_from("trait Drawable { fn draw(&self); }");
    assert!(w.is_empty());
}

#[test]
fn an_impl_in_a_non_test_module_is_collected() {
    // The metadata collector must descend into regular (non-test) modules: an
    // impl living in `mod inner` must count toward the trait's impl set.
    // Guards the recursion in `collect_item_metadata` against being skipped.
    // With it collected, the trait has two impls and no finding; were `mod
    // inner` skipped, the one impl next to the trait would be reported.
    let w = detect_from(
        "trait Drawable { fn draw(&self); } struct Square; impl Drawable for Square { fn draw(&self) {} } \
         mod inner { struct Circle; impl super::Drawable for Circle { fn draw(&self) {} } }",
    );
    assert!(
        w.is_empty(),
        "the impl in `mod inner` was not collected: the trait read as single-impl"
    );
}

#[test]
fn test_disabled_check() {
    super::super::assert_meta_check_disabled(
        "trait D { fn d(&self); } struct C; impl D for C { fn d(&self) {} }",
        StructuralConfig {
            check_sit: false,
            ..StructuralConfig::default()
        },
        detect_sit,
    );
}
