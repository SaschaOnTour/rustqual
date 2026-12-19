//! End to end: what a test reaches although no call names it (TQ-003).

use super::analysed_as;
use super::test_reach::{untested, with_page};

/// `work` runs although nothing calls it by name: code outside the workspace
/// calls the methods of its traits, on whatever value there is.
const IMPLICIT: &[(&str, &str)] = &[
    (
        "struct R; impl fmt::Display for R { fn fmt(&self, f: &mut F) -> X { work(); ok() } }",
        "let _ = R.to_string();",
    ),
    (
        "struct R; impl Drop for R { fn drop(&mut self) { work(); } }",
        "let _ = R;",
    ),
    (
        "struct R; impl Drop for R { fn drop(&mut self) { work(); } }",
        "std::mem::drop(crate::R);",
    ),
    (
        "struct R; impl ops::Index<u8> for R { fn index(&self, i: u8) -> &u8 { work(); &1 } }",
        "let _ = R[0];",
    ),
    (
        "struct R; impl Iterator for R { fn next(&mut self) -> Option<u8> { work(); None } } \
         fn all() -> R { make() }",
        "for x in all() {}",
    ),
    (
        "struct R; struct Outer { r: Option<R> } impl Drop for R { fn drop(&mut self) { work(); } }",
        "let _ = Outer::default();",
    ),
    (
        "struct R; enum Outer { A(R) } impl Drop for R { fn drop(&mut self) { work(); } }",
        "let _: Outer = make();",
    ),
    (
        "struct R; impl Drop for R { fn drop(&mut self) { work(); } } use self::R as Short;",
        "let _ = Short;",
    ),
    (
        "struct R<'a>(&'a u8); impl From<&R<'_>> for u8 { fn from(r: &R) -> u8 { work() } } \
         impl<'a> From<u8> for R<'a> { fn from(x: u8) -> Self { work(); make() } }",
        "let _: R = 1.into();",
    ),
    (
        "struct R; impl std::ops::Not for &R { type Output = u8; fn not(self) -> u8 { work() } }",
        "let _ = !&R;",
    ),
    (
        "mod m { pub trait Display {} } struct R; \
         impl std::fmt::Display for R { fn fmt(&self, f: &mut F) -> X { work(); ok() } }",
        "let _ = R.to_string();",
    ),
    (
        "struct R; macro_rules! show { ($t:ty) => { impl Display for $t { fn fmt(&self) { work(); } } } } \
         show!(R);",
        "let _ = R.to_string();",
    ),
    (
        "#[derive(Deserialize)] struct R { #[serde(default = \"work\")] a: u8 }",
        "let _: R = read();",
    ),
    // Only one of the types in the head need be the test's own.
    (
        "struct R; impl From<R> for u32 { fn from(r: R) -> u32 { work().into() } }",
        "take(R.into());",
    ),
    (
        "struct R; impl Extend<R> for Vec<u8> { fn extend(&mut self, r: R) { work(); } }",
        "grow(R);",
    ),
    (
        "struct R; impl Foreign for [R] { fn go(&self) { work(); } }",
        "each(&[R]);",
    ),
    // A type of the workspace, whatever the standard library has.
    (
        "struct Vec; impl Drop for Vec { fn drop(&mut self) { work(); } }",
        "let _ = Vec;",
    ),
    (
        "struct R; type Other = R; impl fmt::Display for Other { fn fmt(&self, f: &mut F) -> X { work(); ok() } }",
        "let _ = R.to_string();",
    ),
    (
        "struct G<T>(T); struct R; type Other = G<R>; impl Drop for Other { fn drop(&mut self) { work(); } }",
        "let _ = G(make());",
    ),
    // An alias of another file takes nothing from the type.
    (
        "struct Stat; impl Drop for Stat { fn drop(&mut self) { work(); } } \
         mod x { use libc::stat as Stat; fn f(_: Stat) {} }",
        "let _ = Stat;",
    ),
    (
        "struct R; use crate::R as Other; impl Drop for Other { fn drop(&mut self) { work(); } }",
        "let _ = R;",
    ),
    (
        "mod m { pub trait Display {} } use std::fmt::{self, Display}; struct R; \
         impl Display for R { fn fmt(&self, f: &mut F) -> X { work(); ok() } }",
        "let _ = R.to_string();",
    ),
    // A foreign trait named like one of the workspace.
    (
        "use std::fmt; trait Write { fn put(&mut self); } struct R; \
         impl fmt::Write for R { fn write_str(&mut self, s: &str) -> X { work(); ok() } }",
        "write!(R, \"x\");",
    ),
    (
        "struct R; impl ext::Encode for R { const LEN: u8 = work(); }",
        "ext::encode(R);",
    ),
    (
        "struct R; macro_rules! imp { () => { fn next(&mut self) -> Option<u8> { Some(work()) } } } \
         impl Iterator for R { type Item = u8; imp!(); }",
        "for _ in R {}",
    ),
    (
        "struct R; impl Drop for R { fn drop(&mut self) { work(); } } \
         macro_rules! make { ($t:ty) => { let _x: $t = Default::default(); } }",
        "make!(R);",
    ),
    (
        "struct E; type Res<T> = Result<T, E>; impl From<io::Error> for E { fn from(e: io::Error) -> E { work(); E } } \
         fn read() -> Res<String> { Ok(load()?) }",
        "let _ = read();",
    ),
    (
        "struct E; struct R; impl From<io::Error> for E { fn from(e: io::Error) -> E { work(); E } } \
         impl FromStr for R { type Err = E; fn from_str(s: &str) -> Result<Self, Self::Err> { Ok(load()?) } }",
        "let _ = s.parse::<R>();",
    ),
    (
        "trait Shape {} impl fmt::Display for dyn Shape { fn fmt(&self, f: &mut F) -> X { work(); ok() } }",
        "let s: Box<dyn Shape> = make(); let _ = s.to_string();",
    ),
];

#[test]
fn a_test_reaches_what_runs_without_being_called_by_name() {
    for (items, body) in IMPLICIT {
        let found = untested(&with_page(items, body));
        assert!(!found.contains(&"work".to_string()), "{items} {body}");
    }
}

#[test]
fn a_type_a_test_handles_itself_runs_what_its_traits_do() {
    let code = "use fmt::Display; struct R; fn work() -> u8 { 1 }\n\
                impl Display for R { fn fmt(&self, f: &mut F) -> X { work(); ok() } }\n\
                fn main() { work(); }\n\
                #[test] fn unit() { assert_eq!(format!(\"{}\", R), \"\"); }";
    assert_eq!(untested(code), Vec::<String>::new());
}

/// `page` touches nothing of what leads to `work`.
const LEADS_NOWHERE: &[(&str, &str)] = &[
    (
        "struct R; impl From<R> for u32 { fn from(r: R) -> u32 { work().into() } }",
        "let _ = 1u32;",
    ),
    (
        "struct R; impl From<R> for Vec<u32> { fn from(r: R) -> Self { work().into() } }",
        "let _: Vec<u32> = make();",
    ),
    // A value of it has to come from an `R`.
    (
        "struct R; impl From<R> for PathBuf { fn from(r: R) -> Self { work().into() } }",
        "let _ = PathBuf::new();",
    ),
    (
        "struct T; struct R<T>(T); impl<T> From<R<T>> for u32 { fn from(r: R<T>) -> u32 { work().into() } }",
        "let _ = T;",
    ),
    (
        "struct R; macro_rules! imp { ($t:ty) => { impl From<R> for $t { fn from(r: R) -> $t { work() } } } } \
         imp!(u32);",
        "let _ = 1u32;",
    ),
    (
        "struct R; struct Q; impl Add<Self> for R { fn add(self, o: Self) -> Self { work(); o } } \
         impl Q { fn new() -> u8 { Self::zero() } }",
        "Q::new();",
    ),
    (
        "struct R; impl From<crate::R> for u8 { fn from(r: R) -> u8 { work() } }",
        "crate::other();",
    ),
    (
        "struct R; impl From<std::io::Error> for R { fn from(e: std::io::Error) -> R { work(); R } }",
        "io::stdin();",
    ),
    (
        "struct R<'a>(&'a u8); impl<'text> From<R<'text>> for u8 { fn from(r: R) -> u8 { work() } }",
        "text::x();",
    ),
    // What a macro merely wraps is walked as the items it is.
    (
        "macro_rules! cfg_rt { ($($i:item)*) => { $($i)* } } \
         cfg_rt! { struct Z; impl Z { fn unrelated(v: Vec<u8>) -> u8 { v.len(); work() } } }",
        "let _ = v.len();",
    ),
    // Another invocation of the macro is given `work`.
    (
        "fn other() {} macro_rules! gen { ($f:ident, $g:path) => { fn $f() { $g() } } } gen!(a, other); gen!(b, work);",
        "a();",
    ),
    (
        "thread_local! { static X: u8 = 1; static Y: u8 = work(); }",
        "X.with(|x| *x);",
    ),
    // The body of a macro has its own locals, and its matcher names nothing.
    (
        "macro_rules! go { () => { let work = 1; assert_eq!(work, 1); } }",
        "go!();",
    ),
    ("macro_rules! go { () => {}; (work) => { 1 } }", "go!();"),
    // `fn $n` of one macro is not the `$f` another one calls.
    (
        "macro_rules! gen { ($n:ident) => { fn $n() { work(); } } } gen!(a); \
         macro_rules! run { ($f:path) => { $f() } }",
        "run!(other);",
    ),
    // Neither `&mut self` nor `'static str` nor `*const R` declares a name.
    (
        "struct Other(u8); impl Other { fn get(&self) -> u8 { self.0 } } \
         macro_rules! imp { ($t:ident) => { impl $t { fn bump(&mut self) -> u8 { work() } } } } imp!(Used);",
        "let _ = Other(1).get();",
    ),
    (
        "macro_rules! imp { ($t:ident) => { fn bump(s: &'static label, p: *const point) -> u8 { work() } } } imp!(Used);",
        "label(); point();",
    ),
];

#[test]
fn a_test_does_not_reach_what_it_does_not_touch() {
    for (items, body) in LEADS_NOWHERE {
        let found = untested(&with_page(items, body));
        assert!(found.contains(&"work".to_string()), "{items} {body}");
    }
}

#[test]
fn a_type_in_code_only_tests_have_leads_to_what_its_traits_do() {
    let code =
        "struct R; fn work() -> u8 { 1 }\nimpl Drop for R { fn drop(&mut self) { work(); } }\n\
                fn main() { work(); }\n\
                #[cfg(test)] mod tests { #[wasm_bindgen_test] fn a() { let _x = R; } }";
    assert_eq!(untested(code), Vec::<String>::new());
}

#[test]
fn what_a_macro_wraps_is_no_contact_of_a_test() {
    let code = "fn work() -> u8 { 1 }\nmacro_rules! cfg_rt { ($($i:item)*) => { $($i)* } }\n\
                cfg_rt! { struct Z; impl Z { fn unrelated(v: Vec<u8>) -> u8 { v.len(); work() } } }\n\
                fn main() { work(); }\n\
                #[test] fn unit() { let v: Vec<u8> = Vec::new(); assert_eq!(v.len(), 0); }";
    let findings = analysed_as("src/main.rs", code).findings;
    let without_sut = |f: &&crate::domain::findings::TqFinding| f.function_name == "unit";
    assert_eq!(findings.test_quality.iter().filter(without_sut).count(), 1);
}
