use super::*;

#[test]
fn allow_dead_code_is_inherited_by_functions_too() {
    // DRY-002 reads the same attribute and must inherit it the same way, or the
    // two dead-code checks would disagree about one file.
    let cfg_test_files = HashSet::new();
    let empty = std::collections::HashMap::new();
    let found = detect_dead_code(
        &parse("#![allow(dead_code)]\nfn intentional() {}"),
        &empty,
        &empty,
        &cfg_test_files,
    );
    assert!(
        found.is_empty(),
        "inherited allow covers functions: {found:?}"
    );

    let in_mod = detect_dead_code(
        &parse("#[allow(dead_code)]\nmod generated { fn generated() {} }"),
        &empty,
        &empty,
        &cfg_test_files,
    );
    assert!(
        in_mod.is_empty(),
        "module-level allow covers functions: {in_mod:?}"
    );
}

#[test]
fn allow_dead_code_is_inherited_from_an_enclosing_impl() {
    // The common generated-code shape: one attribute on the impl block rather
    // than one per method.
    let empty = std::collections::HashMap::new();
    let found = detect_dead_code(
        &parse("struct Generated;\n#[allow(dead_code)]\nimpl Generated { fn helper() {} }"),
        &empty,
        &empty,
        &HashSet::new(),
    );
    assert!(
        found.iter().all(|w| w.function_name != "helper"),
        "impl-level allow covers its methods: {found:?}"
    );
}

#[test]
fn an_ffi_export_is_not_dead_code() {
    // The counterpart of the DRY-006 case: an exported function's caller is a
    // linker, so no call site exists in the workspace by design. Both spellings
    // count, including Rust 2024's `#[unsafe(no_mangle)]`.
    let bare = dead_code_warnings(&parse(
        "#[no_mangle]\npub extern \"C\" fn plugin_entry() {}",
    ));
    assert!(bare.is_empty(), "{bare:?}");
    let edition_2024 = dead_code_warnings(&parse(
        "#[unsafe(no_mangle)]\npub extern \"C\" fn plugin_entry() {}",
    ));
    assert!(edition_2024.is_empty(), "{edition_2024:?}");
}

#[test]
fn what_the_compiler_calls_is_not_dead_code() {
    for attribute in [
        "#[proc_macro]",
        "#[proc_macro_derive(Custom, attributes(custom))]",
        "#[proc_macro_attribute]",
        "#[panic_handler]",
        "#[alloc_error_handler]",
        "#[bench]",
        "#[divan::bench]",
        "#[cfg_attr(not(test), panic_handler)]",
        "#[cfg_attr(feature = \"ffi\", unsafe(no_mangle))]",
    ] {
        let code =
            format!("{attribute}\npub fn entry(input: TokenStream) -> TokenStream {{ input }}");
        let found = dead_code_warnings(&parse(&code));
        assert!(found.is_empty(), "{attribute}: {found:?}");
    }
}

#[test]
fn a_cfg_attr_that_exports_nothing_excuses_nothing() {
    // `bench` is the condition here, and a test build's export is none for
    // anyone outside.
    for attribute in [
        "#[cfg_attr(bench, inline)]",
        "#[cfg_attr(any(used, unix), inline)]",
        "#[cfg_attr(test, unsafe(no_mangle))]",
    ] {
        let found = dead_code_warnings(&parse(&format!("{attribute}\npub fn entry() {{}}")));
        assert_eq!(found.len(), 1, "{attribute}");
    }
}

#[test]
fn allow_dead_code_is_inherited_across_the_file_boundary() {
    // A lint level covers everything below it and does not stop at the file a
    // module happens to live in. DRY-002 read only the declaring file's own
    // attributes, so a function the author had excused one level up was still
    // reported — a false finding by the rule this check documents.
    let excused = parse2(
        "src/lib.rs",
        "#![allow(dead_code)]\npub mod inner;",
        "src/inner.rs",
        "pub fn unused() {}",
    );
    assert!(dead_code_warnings(&excused).is_empty());
    let on_the_declaration = parse2(
        "src/lib.rs",
        "#[allow(dead_code)]\npub mod inner;",
        "src/inner.rs",
        "pub fn unused() {}",
    );
    assert!(dead_code_warnings(&on_the_declaration).is_empty());
    let reported = parse2(
        "src/lib.rs",
        "pub mod inner;",
        "src/inner.rs",
        "pub fn unused() {}",
    );
    assert_eq!(
        dead_code_warnings(&reported).len(),
        1,
        "without the allow it is still dead"
    );
}
