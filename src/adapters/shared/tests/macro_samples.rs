use crate::adapters::shared::macro_samples::sample_expansions;

#[test]
fn a_sample_puts_a_placeholder_where_a_metavariable_stands() {
    for (rule, expected) in [
        ("($x:expr) => { f($x) }", "f(__rustqual_fragment)"),
        ("() => { $crate::f() }", "crate::f()"),
        ("($v:vis) => { $v fn a() {} }", "fn a() {}"),
        ("($i:item) => { $i }", ""),
        ("($b:block) => { loop $b }", "loop {}"),
        ("($l:lifetime) => { &$l u8 }", "&'__rustqual_fragment u8"),
        // Found inside a repetition, at whatever depth.
        ("($([$v:vis])*) => { $($v struct A;)* }", "struct A;"),
        ("($($x:expr),*) => { [$($x),*] }", "[__rustqual_fragment]"),
        ("($($x:expr),+) => { [$($x),+] }", "[__rustqual_fragment]"),
        (
            "($($x:expr)*) => { $($x;)* g() }",
            "__rustqual_fragment; g()",
        ),
        (
            "($($x:expr)?) => { [$($x)? + 1] }",
            "[__rustqual_fragment + 1]",
        ),
        (
            "($($k:expr => $v:expr),+) => { $($k($v))+ }",
            "__rustqual_fragment(__rustqual_fragment)",
        ),
        ("($($x:expr)&&*) => { $($x)&&* }", "__rustqual_fragment"),
        ("() => { a * b }", "a * b"),
    ] {
        let samples = sample_expansions(&rule.parse().unwrap());
        let samples: Vec<String> = samples.iter().map(|s| s.to_string()).collect();
        let expected: proc_macro2::TokenStream = expected.parse().unwrap();
        assert_eq!(samples, [expected.to_string()], "{rule}");
    }
}

#[test]
fn every_rule_gives_a_sample() {
    let definition = "() => { a() }; ($x:expr) => { b($x) };".parse().unwrap();
    assert_eq!(sample_expansions(&definition).len(), 2);
}
