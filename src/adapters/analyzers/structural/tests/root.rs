use crate::adapters::analyzers::structural::*;

/// Metadata of `source` as the single production file `lib.rs`.
fn metadata_of(source: &str) -> StructuralMetadata {
    let syntax = syn::parse_file(source).expect("test source");
    let parsed = vec![("lib.rs".to_string(), source.to_string(), syntax)];
    collect_metadata(
        &parsed,
        &std::collections::HashSet::new(),
        &crate::adapters::shared::crate_roots::CrateRoots::of_parsed(&parsed, None),
    )
}

#[test]
fn test_structural_analysis_default_empty() {
    let analysis = StructuralAnalysis::default();
    assert!(analysis.warnings.is_empty());
}

#[test]
fn test_collect_metadata_empty() {
    let parsed: Vec<(String, String, syn::File)> = vec![];
    let meta = collect_metadata(
        &parsed,
        &std::collections::HashSet::new(),
        &crate::adapters::shared::crate_roots::CrateRoots::of_parsed(&parsed, None),
    );
    assert!(meta.enum_defs.is_empty());
    assert!(meta.type_defs.is_empty());
    assert!(meta.trait_defs.is_empty());
}

#[test]
fn test_collect_metadata_enum() {
    let source = "pub enum Color { Red, Green, Blue }";
    let meta = metadata_of(source);
    assert!(meta.enum_defs.contains_key("Color"));
    let (file, variants) = &meta.enum_defs["Color"];
    assert_eq!(file, "lib.rs");
    assert_eq!(variants, &["Red", "Green", "Blue"]);
}

#[test]
fn test_collect_metadata_struct_and_impl() {
    let source = "struct Foo {} impl Foo { fn bar() {} }";
    let meta = metadata_of(source);
    assert_eq!(meta.type_defs.get("Foo"), Some(&vec!["lib.rs".to_string()]));
    assert_eq!(meta.inherent_impls.len(), 1);
    assert_eq!(meta.inherent_impls[0].0, "Foo");
}

#[test]
fn test_collect_metadata_trait_and_impl() {
    let source = "trait Drawable { fn draw(&self); } struct Circle; impl Drawable for Circle { fn draw(&self) {} }";
    let meta = metadata_of(source);
    assert!(meta.trait_defs.contains_key("Drawable"));
    assert!(!meta.trait_defs["Drawable"][0].is_pub);
    assert_eq!(meta.trait_defs["Drawable"][0].method_count, 1);
    assert_eq!(meta.trait_impls["Drawable"].len(), 1);
}

#[test]
fn test_cfg_test_module_excluded() {
    let source = "#[cfg(test)] mod tests { struct TestOnly; }";
    let meta = metadata_of(source);
    assert!(!meta.type_defs.contains_key("TestOnly"));
}
