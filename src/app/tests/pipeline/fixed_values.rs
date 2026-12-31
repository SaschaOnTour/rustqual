//! A trivial function that gives back a fixed value has no magic numbers.

use super::analysed_as;
use super::function_kinds::reported;
use crate::domain::findings::ComplexityFindingKind as Kind;

/// Whether no magic number is reported in `code`.
fn is_quiet(code: &str) -> bool {
    let found = reported(&analysed_as("src/lib.rs", code));
    !found.contains(&Kind::MagicNumber)
}

/// As in a `const`, the name says what the number is.
#[test]
fn a_function_that_gives_back_a_fixed_value_names_it() {
    for (code, quiet) in [
        ("fn f() -> u16 { 8080 }", true),
        ("fn f() -> i16 { -77 }", true),
        ("fn f() -> u64 { 60 * 61 }", false),
        // `f` says nothing about the number `new` gets.
        (
            "impl S { fn f() -> Self { Self::new(61) } fn new(_: u8) {} }",
            false,
        ),
        ("fn f() -> u64 { return 61; }", true),
        ("fn f() -> S { S { a: \"a\".to_string(), b: 61 } }", true),
        ("fn f() -> S { S { a: \"a\".to_owned(), b: 61 } }", true),
        ("fn f() -> S { S { a: \"a\".into(), b: 61 } }", true),
        ("fn f() -> S { S { a: [A].to_vec(), b: 61 } }", true),
        ("fn f() -> S { S { a: std::vec![], b: 61 } }", true),
        ("fn f() -> S { S { a: limits::MAX, b: -(61.5) } }", true),
        ("fn f() -> S { S { a: smallvec![A, B], b: 61 } }", true),
        ("fn f() -> S { S { a: vec![A; 3], b: 61 } }", true),
        ("fn f(a: u8) -> S { S { a: vec![a], b: 61 } }", false),
        ("fn f() -> S { S { a: now!(), b: 61 } }", false),
        ("fn f() -> S { S { a: noop, b: 61 } }", true),
        ("fn f() -> S { S { a: Shape::Circle, b: 61 } }", true),
        ("fn f() -> u16 { return start(8080); }", false),
        ("fn f(a: u8) -> S { S { a: a::make, b: 61 } }", true),
        ("fn f((x, _): (u8, u8)) -> S { S { a: x, b: 61 } }", false),
        ("impl S { fn f(self) -> (S, u8) { (self, 61) } }", false),
        ("fn f() -> RangeInclusive<f32> { 8.5..=72.5 }", true),
        ("fn f(a: u8) -> Range<u8> { a..72 }", false),
        ("fn f() -> &'static [u8] { &[61, 62][..] }", true),
        ("fn f() -> u8 { Conn::open(61).read() }", false),
        ("fn f() -> Duration { Duration::from_secs(61) }", true),
        ("fn f() -> Option<u8> { Some(61) }", true),
        (
            "fn f() -> &'static [(u8, f64)] { &[(32, 0.5), (33, 0.6)] }",
            true,
        ),
        ("fn f() -> [u8; 99] { [7; 99] }", true),
        (
            "impl S { fn f() -> Self { Self { a: 61, b: MAX, c: 7 as u8 } } }",
            true,
        ),
        ("fn f(a: u16) -> u16 { a + 8080 }", false),
        ("fn f(a: u16) -> Option<u8> { Some(61) }", true),
        ("fn f(a: u16) -> S { S { a, b: 61 } }", false),
        ("fn f(a: u16) -> S { S { a: 1, ..s(61) } }", false),
        ("impl S { fn f(&self) -> u16 { 8080 } }", true),
        ("impl S { fn f(&self) -> u16 { self.a + 8080 } }", false),
        ("fn f() -> bool { start(8080) }", false),
        ("fn f() -> u16 { open().read(8080) }", false),
        ("fn f() -> u16 { let a = 8080; a }", false),
        ("fn f() -> u16 { if x() { 8080 } else { 8081 } }", false),
    ] {
        assert_eq!(is_quiet(code), quiet, "{code}");
    }
}

/// A call that may give another value each time is no maker, and a name the caller
/// hands in is taken, however it is spelled. Neither a type nor a block is.
#[test]
fn what_the_caller_hands_in_or_a_call_makes_is_not_fixed() {
    for (code, quiet) in [
        ("fn f() -> (Instant, u8) { (Instant::now(), 61) }", false),
        (
            "fn f() -> Result<Socket> { Socket::bind((HOST, 8080)) }",
            false,
        ),
        ("fn f(Make: fn(u8) -> u8) -> u8 { Make(61) }", false),
        ("fn f(r#a: u8) -> (u8, u8) { (a, 61) }", false),
        ("fn f(a: u8) -> (u8, u8) { (r#a, 61) }", false),
        ("fn f<const N: u8>() -> (u8, u8) { (N, 61) }", false),
        (
            "impl<const N: u8> S<N> { fn f() -> (u8, u8) { (N, 61) } }",
            false,
        ),
        (
            "trait T<const N: u8> { fn f() -> (u8, u8) { (N, 61) } }",
            false,
        ),
        ("impl<T> S<T> { fn f() -> (u8, u8) { (N, 61) } }", true),
        ("fn f(_: V) -> (V, u8) { (V, 61) }", true),
        ("fn f(_: [u8; N]) -> (usize, u8) { (N, 61) }", true),
        ("fn f() -> (Instant, u8) { (clockvec!(), 61) }", false),
        ("fn f() -> u8 { { 61 } }", true),
        ("fn f() -> u8 { const { 61 } }", true),
        ("fn f() -> Vec<u8> { Vec::with_capacity(61) }", true),
        ("fn f() -> u32 { u32::from_be_bytes([255, 0, 0, 0]) }", true),
        ("fn f() -> u64 { u64::from(61u8) }", true),
        ("fn f() -> Duration { Duration::new(5, 61) }", true),
        ("fn f() -> Token { Token::new_random(61) }", false),
        ("fn f() -> Pool { pool::with_size(61) }", false),
        ("fn f() -> Conn { Conn::open(61) }", false),
        ("fn f() -> S { new(61) }", false),
        ("fn f() -> Duration { std::time::Duration::from_secs(61) }", true),
        ("fn f() -> Duration { <std::time::Duration>::from_secs(61) }", true),
        ("fn f() -> u32 { <u32>::from(61u8) }", true),
        ("fn f() -> Clock { <clock>::from_secs(61) }", false),
        ("fn f() -> S { S { a: r#vec![A], b: 61 } }", true),
        (
            "impl Default for S { fn default() -> Self { Self::new(61) } } impl S { fn new(_: u8) {} }",
            false,
        ),
        ("fn f() -> Rng { rand::from_entropy(61) }", false),
        (
            "impl Default for C { fn default() -> Self { Self { tries: 3, wait: ms(61) } } }",
            false,
        ),
        (
            "impl Default for C { fn default() -> Self { Self { tries: 3, wait: Ms(61) } } }",
            true,
        ),
        (
            "fn f() -> S { S { a: Default::default(), b: [A::default(); 61] } }",
            true,
        ),
    ] {
        assert_eq!(is_quiet(code), quiet, "{code}");
    }
}

/// One part that may be another one each time, and the name says nothing any more.
#[test]
fn a_value_is_fixed_only_if_all_its_parts_are() {
    for value in [
        "S(a, 61)",
        "(get())(61)",
        "[a, 61]",
        "(a, 61)",
        "[start(61); MAX]",
        "[0; size(61)]",
        "start(61) as u16",
        "&start(61)",
        "-start(61)",
        "(start(61))",
        "S(61).to_vec(a)",
        "start(61).into()",
        "61..end()",
        "S { a: TABLE[a], b: 61 }",
        "start(61)[0]",
        "{ start(61); MAX }",
    ] {
        let code = format!("fn f(a: u16) -> S {{ {value} }}");
        let found = reported(&analysed_as("src/lib.rs", &code));
        assert_eq!(found, [Kind::MagicNumber], "{code}");
    }
    for body in ["Server::start(8080);", "Server::start(8080)"] {
        let found = reported(&analysed_as("src/lib.rs", &format!("fn f() {{ {body} }}")));
        assert_eq!(found, [Kind::MagicNumber], "gives nothing back: {body}");
    }
}

/// A call through a trait is no own call where the same call written without
/// the trait is none (`u64::from`): a fixed value made by it stays one, also
/// beside a workspace `impl From` (#89 review).
#[test]
fn a_call_through_a_trait_keeps_a_fixed_value_fixed() {
    let made =
        "pub struct W(pub u64);\nimpl From<u8> for W { fn from(v: u8) -> Self { W(v as u64) } }\n";
    for call in ["<u64 as From<u8>>::from(100)", "u64::from(100u8)"] {
        let code = format!("{made}pub fn hundred() -> u64 {{ {call} }}\n");
        assert!(is_quiet(&code), "{call}");
    }
}
