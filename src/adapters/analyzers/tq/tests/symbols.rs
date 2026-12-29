use crate::adapters::analyzers::tq::symbols::function_of;

/// Each symbol of a report names one function and what it belongs to: its
/// type for a method, its module or outer function for a free one. Taken
/// from real `llvm-cov` output; the scanner read back-references (`B2_`) as
/// lengths and type arguments as names before.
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
        let found = function_of(symbol);
        let expected = Some((name.to_string(), owner.map(str::to_string)));
        assert_eq!(found, expected, "{symbol}");
    }
}
