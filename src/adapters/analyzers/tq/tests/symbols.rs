use crate::adapters::analyzers::tq::symbols::{function_name, run_key};

/// Each symbol of a report names one function. Taken from real `llvm-cov`
/// output; the scanner read back-references (`B2_`) as lengths and type
/// arguments as names before. `(symbol, function)`.
type Case = (&'static str, &'static str);

/// Rust's own `v0` mangling.
const V0: &[Case] = &[
    ("_RNvMCs4q5wbpfGIrs_14probe_cov_sameNtB2_1B1q", "q"),
    ("_RNvCs4q5wbpfGIrs_14probe_cov_same1q", "q"),
    ("_RINvCs3g0yFHUHh70_13probe_cov_gen3foopEB2_", "foo"),
    ("_RINvCsYOqzBR60ui_5probe3genhEB2_", "gen"),
    ("_RNvMs_CsYOqzBR60ui_5probeINtB4_1BhE3getB4_", "get"),
    // A closure's runs are its function's.
    ("_RNCNvMs_CsYOqzBR60ui_5probeINtB6_1BhE3get0B6_", "get"),
    ("_RNvNvCsYOqzBR60ui_5probe5outer5inner", "inner"),
    ("_RNvNtCsYOqzBR60ui_5probe1m4free", "free"),
    ("_RNvXCsYOqzBR60ui_5probeINtB2_1BhENtB2_1T1qB2_", "q"),
    ("_RNvYINtCsYOqzBR60ui_5probe1BhENtB5_1T1dB5_", "d"),
    (
        "_RNvCsgABWfZxqfrq_8rust_out13sha256_digest",
        "sha256_digest",
    ),
];

/// The legacy mangling and a demangled name.
const OTHERS: &[Case] = &[
    ("_ZN6sample1B1q17h0123456789abcdefE", "q"),
    ("_ZN6sample1q17h0123456789abcdefE", "q"),
    ("<impl Foo<A, B>>::bar", "bar"),
];

#[test]
fn a_symbol_names_its_function() {
    for (symbol, name) in V0.iter().chain(OTHERS) {
        assert_eq!(function_name(symbol).as_deref(), Some(*name), "{symbol}");
    }
}

/// A symbol that is only the type of an `impl` names no function.
#[test]
fn a_symbol_of_a_type_alone_names_no_function() {
    assert_eq!(function_name("<impl Foo<A>>"), None);
}

/// A Rust symbol, mangled or demangled to a path, is filed under its
/// function's name; anything else is a linker symbol (`#[no_mangle]`,
/// `#[export_name]`, a C function), filed under itself behind `@`, which no
/// Rust function's key is (#89 R9-01, R9-02).
#[test]
fn a_linker_symbol_is_filed_apart_from_rust_names() {
    let rust = [
        "_RNvCs4q5wbpfGIrs_14probe_cov_same1q",
        "_ZN6sample1q17h0123456789abcdefE",
        "probe::q",
        "<probe::B as probe::T>::q",
    ];
    let keys: Vec<Option<String>> = rust.iter().map(|s| run_key(s)).collect();
    assert!(keys.iter().all(|k| k.as_deref() == Some("q")), "{keys:?}");
    let linker = ["q", "r#q", "other_export"];
    let keys: Vec<Option<String>> = linker.iter().map(|s| run_key(s)).collect();
    let behind_at: Vec<Option<String>> = linker.iter().map(|s| Some(format!("@{s}"))).collect();
    assert_eq!(keys, behind_at);
}
