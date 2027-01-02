//! Functions named in an attribute and nowhere else: whoever reads the
//! attribute generates the call.

use super::value_uses::check;
use super::*;

#[test]
fn a_function_a_serde_attribute_names_is_in_use() {
    check(
        &[
            // A key with a value that is no function comes first.
            "fn work() {} struct S { #[serde(rename = \"p\", default = \"work\")] p: u8 } fn main() {}",
            "fn work() {} struct S { #[serde(rename(serialize = \"p\"), default = \"work\")] p: u8 } fn main() {}",
            "fn work() {} struct S { #[serde(default, deserialize_with = \"work\")] p: u8 } fn main() {}",
            "fn work() {} struct S { #[serde(skip_serializing_if = \"work\")] p: u8 } fn main() {}",
            "fn work() {} struct S { #[serde(skip_serializing_if = \"Option::is_none\", deserialize_with = \"work\")] p: u8 } fn main() {}",
            "fn work() {} struct S { #[serde(getter = \"m::work\")] p: u8 } fn main() {}",
            "fn work<const B: bool>() {} struct S { #[serde(default = \"work::<true>\")] p: u8 } fn main() {}",
            "fn main() { let work = 1; fn work() {} struct S { #[serde(default = \"work\")] p: u8 } }",
            // On a container, a variant, and behind `cfg_attr`.
            "fn work() {} #[serde(default = \"work\")] struct S { p: u8 } fn main() {}",
            "fn work() {} enum E { #[serde(deserialize_with = \"work\")] A(u8) } fn main() {}",
            "fn work() {} struct S { #[cfg_attr(feature = \"serde\", serde(default = \"work\"))] p: u8 } fn main() {}",
        ],
        None,
    );
}

#[test]
fn a_function_another_derive_names_in_a_string_is_in_use() {
    // borsh, darling, der, schemars and proptest-derive follow serde: a key
    // `default`, `with` or `…_with` names a function, and so does a string
    // that calls one or names it by a path.
    check(
        &[
            "mod m { pub fn work() {} } struct S { #[borsh(serialize_with = \"m::work\")] p: u8 } fn main() {}",
            "fn work() {} struct S { #[borsh(deserialize_with_bounded = \"work\")] p: u8 } fn main() {}",
            "fn work() {} struct S { #[darling(default = \"work\")] p: u8 } fn main() {}",
            "fn work() {} struct S { #[darling(skip, with = \"work\")] p: u8 } fn main() {}",
            "fn work() {} struct S { #[asn1(type = \"BOOLEAN\", default = \"work\")] p: u8 } fn main() {}",
            "fn work<T>() {} struct S { #[schemars(schema_with = \"work::<T>\")] p: u8 } fn main() {}",
            "fn work() {} struct S { #[proptest(strategy = \"work()\")] p: u8 } fn main() {}",
            "mod m { pub fn work() {} } struct S { #[proptest(value = \"m::work(1)\")] p: u8 } fn main() {}",
            // A path among arguments that do not read as keys and values.
            "fn work() {} #[validator(formats = { \"email\" => crate::work })] struct V; fn main() {}",
        ],
        None,
    );
    // Where only a test build gives the attribute, only tests use it.
    check(
        &[
            "fn work() {} struct S { #[cfg_attr(test, proptest(strategy = \"work()\"))] p: u8 } fn main() {}",
        ],
        Some(DeadCodeKind::TestOnly),
    );
}

#[test]
fn a_path_in_an_attribute_is_a_use() {
    check(
        &[
            "fn work() {} struct S { #[arg(short = 'D', value_name = \"X\", value_parser = work)] p: u8 } fn main() {}",
            "fn work() {} struct S { #[arg(long, value_parser(work))] p: u8 } fn main() {}",
            "fn work() {} struct S { #[arg(value_parser = work::<u8>)] p: u8 } fn main() {}",
            "fn work() {} struct S { #[arg(long, default_value_t = work())] p: u8 } fn main() {}",
            "struct P; impl P { fn work() {} } struct S { #[darling(map = P::work)] p: u8 } fn main() {}",
            "fn work() {} #[instrument(skip(x), fields(a = work()))] fn main() {}",
            "fn work() {} #[instrument(fields(a = work))] fn main() {}",
            // Neither the comma nor what follows the name reads as Rust.
            "fn work() {} struct S { #[arg(value_parser = work::<String, i32>)] p: u8 } fn main() {}",
            "fn work() {} #[error(\"bad {}\", work(.0))] struct E(u8); fn main() {}",
            "mod m { pub fn work() {} } #[error(\"bad {}\", m::work(.0))] struct E(u8); fn main() {}",
            "fn work() {} #[instrument(fields(a = %work(x)))] fn main() {}",
        ],
        None,
    );
    check(
        &[
            "struct P; impl P { fn work() {} } fn main() {} #[rstest] #[case(P::work, 5)] fn t(#[case] f: F) {}",
            "fn work() {} struct S { #[cfg_attr(test, serde(default = \"work\"))] p: u8 } fn main() {}",
            "fn work() {} struct S { #[cfg_attr(test, cfg_attr(unix, serde(default = \"work\")))] p: u8 } fn main() {}",
            "fn work() {} fn main() {} #[rstest] #[case(work)] fn t(#[case] f: F) {}",
            "fn work() {} fn main() {} #[rstest] #[case::named(work)] fn t(#[case] f: F) {}",
            "fn work() {} fn main() {} #[rstest] #[case(work(1), 1)] fn t(#[case] f: F) {}",
            "fn work() {} fn main() {} #[rstest] fn t(#[values(work)] f: F) {}",
            "fn work() {} fn main() {} #[test_case(1 => using work)] fn t(x: u8) {}",
            "fn work() {} fn main() {} #[test_matrix([1, 2] => using work)] fn t(x: u8) {}",
        ],
        Some(DeadCodeKind::TestOnly),
    );
}

#[test]
fn a_word_in_an_attribute_is_no_use() {
    check(
        &[
            "fn work() {} struct S { #[arg(work, long)] p: u8 } fn main() {}",
            "fn work() {} struct S { #[arg(work = 3)] p: u8 } fn main() {}",
            "fn work() {} struct S { #[serde(work(serialize = \"p\"))] p: u8 } fn main() {}",
            "fn work() {} struct S { #[serde(rename = \"work\")] p: u8 } fn main() {}",
            "fn work() {} struct S { #[darling(rename = \"work\")] p: u8 } fn main() {}",
            "fn work() {} #[zerocopy(crate = \"work\")] struct S; fn main() {}",
            "fn work() {} extern \"C\" { #[bindgen(method, getter = \"work\")] fn other(); } fn main() {}",
            "fn work() {} struct S { #[proptest(name = \"work\")] p: u8 } fn main() {}",
            "fn work() {} #[cfg(work)] fn other() {} fn main() { other(); }",
            "fn work() {} #[derive(work)] struct S; fn main() {}",
            "fn work() {} #[repr(work(8))] struct S; fn main() {}",
            "fn work() {} #[builder(setter(work))] struct S; fn main() {}",
            "fn work() {} #[doc = \"work\"] struct S; fn main() {}",
            "fn work() {} #[cfg_attr(work, inline)] fn main() {}",
            "fn work() {} #[cfg_attr(any(work(x)), inline)] fn main() {}",
            "fn work() {} #[cfg(any(work(x)))] fn other() {} fn main() { other(); }",
        ],
        Some(DeadCodeKind::Uncalled),
    );
}
