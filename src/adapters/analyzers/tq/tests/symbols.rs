use crate::adapters::analyzers::tq::symbols::function_of;

/// Each symbol of a report names one function and what it belongs to: its
/// type for a method, its module or outer function for a free one, among the
/// names in front of it. Taken from real `llvm-cov` output; the scanner read
/// back-references (`B2_`) as lengths and type arguments as names before.
/// `(symbol, function, owner)`.
type Case = (&'static str, &'static str, Option<&'static str>);

/// Rust's own `v0` mangling.
const V0: &[Case] = &[
    (
        "_RNvMCs4q5wbpfGIrs_14probe_cov_sameNtB2_1B1q",
        "q",
        Some("B"),
    ),
    (
        "_RNvCs4q5wbpfGIrs_14probe_cov_same1q",
        "q",
        Some("probe_cov_same"),
    ),
    (
        "_RINvCs3g0yFHUHh70_13probe_cov_gen3foopEB2_",
        "foo",
        Some("probe_cov_gen"),
    ),
    ("_RINvCsYOqzBR60ui_5probe3genhEB2_", "gen", Some("probe")),
    (
        "_RNvMs_CsYOqzBR60ui_5probeINtB4_1BhE3getB4_",
        "get",
        Some("B"),
    ),
    // A closure's runs are its function's.
    (
        "_RNCNvMs_CsYOqzBR60ui_5probeINtB6_1BhE3get0B6_",
        "get",
        Some("B"),
    ),
    (
        "_RNvNvCsYOqzBR60ui_5probe5outer5inner",
        "inner",
        Some("outer"),
    ),
    ("_RNvNtCsYOqzBR60ui_5probe1m4free", "free", Some("m")),
    (
        "_RNvXCsYOqzBR60ui_5probeINtB2_1BhENtB2_1T1qB2_",
        "q",
        Some("B"),
    ),
    (
        "_RNvYINtCsYOqzBR60ui_5probe1BhENtB5_1T1dB5_",
        "d",
        Some("B"),
    ),
    (
        "_RNvCsgABWfZxqfrq_8rust_out13sha256_digest",
        "sha256_digest",
        Some("rust_out"),
    ),
];

/// The legacy mangling, a demangled name and a plain one.
const OTHERS: &[Case] = &[
    ("_ZN6sample1B1q17h0123456789abcdefE", "q", Some("B")),
    ("_ZN6sample1q17h0123456789abcdefE", "q", Some("sample")),
    ("<impl Foo<A, B>>::bar", "bar", Some("Foo")),
    ("plain_name", "plain_name", None),
];

#[test]
fn a_symbol_names_its_function_and_owner() {
    for (symbol, name, owner) in V0.iter().chain(OTHERS) {
        let (found, path) = function_of(symbol).unwrap();
        assert_eq!(found, *name, "{symbol}");
        match owner {
            Some(owner) => assert!(path.iter().any(|w| w == owner), "{symbol}: {path:?}"),
            None => assert!(path.is_empty(), "{symbol}: {path:?}"),
        }
    }
}

/// The names in front come in order, the trait of an `impl` and its type
/// arguments too: they tell namesakes on one line apart.
#[test]
fn a_symbol_keeps_the_names_in_front_in_order() {
    let words = |symbol: &str| function_of(symbol).map(|(_, path)| path.join(" "));
    let method = words("<probe::m::B<u8> as probe::T>::q");
    assert_eq!(method.as_deref(), Some("probe m B u8 as probe T"));
    let local = words("_RNvNvCsYOqzBR60ui_5probe5outer5inner");
    assert_eq!(local.as_deref(), Some("probe outer"));
}

/// A symbol that is only the type of an `impl` names no function.
#[test]
fn a_symbol_of_a_type_alone_names_no_function() {
    assert_eq!(function_of("<impl Foo<A>>"), None);
}

/// A bracket or a comma in a `char` argument divides nothing (#89 R6-08).
#[test]
fn a_char_argument_is_one_argument() {
    use crate::adapters::analyzers::tq::symbols::type_arguments;
    assert_eq!(type_arguments("B<'<', u8>"), vec!["'<'", "u8"]);
    assert_eq!(type_arguments("B<',', u8>"), vec!["','", "u8"]);
}
