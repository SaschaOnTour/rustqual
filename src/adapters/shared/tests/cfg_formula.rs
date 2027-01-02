//! Conditions as formulas: what rustqual decides about a build, where it
//! cannot try every one, and where it cannot read a condition at all.

use crate::adapters::shared::cfg_formula::Formula;
use crate::adapters::shared::cfg_test::never_present;
use crate::adapters::shared::cfg_test_files::mount_conditions;
use crate::adapters::shared::child_paths::ChildPathResolver;
use crate::adapters::shared::crate_roots::CrateRoots;

/// `all(test, feature = "0", …)` over more features than are tried one by one.
fn test_and_many_features(more: Formula) -> Formula {
    let features = (0..20).map(|i| Formula::atom(&format!("feature=\"{i}\"")));
    features.fold(Formula::atom("test").and(more), Formula::and)
}

#[test]
fn beyond_the_atoms_tried_one_by_one_test_still_decides() {
    assert!(test_and_many_features(Formula::True).can_hold());
    let contradiction = test_and_many_features(Formula::atom("test").not());
    assert!(contradiction.never_holds());
    // A build without `test` is tried too.
    let features = (0..20).map(|i| Formula::atom(&format!("feature=\"{i}\"")));
    let without = features.fold(Formula::atom("test").not(), Formula::and);
    assert!(without.can_hold());
}

fn attrs(code: &str) -> Vec<syn::Attribute> {
    let item: syn::ItemFn = syn::parse_str(&format!("{code} fn f() {{}}")).expect("an item");
    item.attrs
}

#[test]
fn a_condition_that_cannot_be_read_may_hold() {
    for code in [
        "#[cfg(1)]",
        "#[cfg]",
        "#[cfg = \"x\"]",
        "#[cfg_attr(1, cfg(any()))]",
        "#[cfg_attr()]",
    ] {
        assert!(!never_present(&attrs(code)), "{code}");
    }
}

#[test]
fn a_file_no_walk_saw_is_there_in_every_build_at_no_excused_level() {
    let lib: syn::File = syn::parse_str("pub fn f() {}").expect("a file");
    let parsed = vec![("src/lib.rs".to_string(), String::new(), lib)];
    let roots = CrateRoots::of_parsed(&parsed, None);
    let refs: Vec<(&str, &syn::File)> = parsed.iter().map(|(p, _, f)| (p.as_str(), f)).collect();
    let resolver = ChildPathResolver::from_parsed(&refs, &roots);
    let conditions = mount_conditions(&refs, &resolver, &roots);
    let arrival = conditions.of_file("src/elsewhere.rs");
    assert!(arrival.present.clone().not().never_holds());
    assert!(!arrival.levels.excuses(&arrival.present));
}

#[test]
fn only_a_key_a_target_has_one_value_of_may_not_hold_twice() {
    let both = |key: &str| {
        Formula::atom(&format!("{key}=\"a\"")).and(Formula::atom(&format!("{key}=\"b\"")))
    };
    assert!(both("target_os").never_holds());
    for key in [
        "target_feature",
        "target_has_atomic",
        "feature",
        "target_family",
    ] {
        assert!(both(key).can_hold(), "{key}");
    }
}
