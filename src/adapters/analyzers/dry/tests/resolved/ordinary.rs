//! Ordinary code around the places the index explains and those it does not.

use super::{indexed, verdict, verdict_on, Verdict};

const LEN: &str = "pub fn ‹+len@b›() {}";
const METHOD: &str =
    "pub struct ‹+T=T#@b›; impl ‹T=T#@b› { pub fn ‹+len=impl#[T]len().@b›(&self) {} }";

/// What it is, the name in question, the code that declares it, and other code.
type Case = (&'static str, &'static str, &'static str, &'static str);

const OPEN: [Case; 12] = [
    ("`Self` in a macro body", "len", METHOD, "macro_rules! m { () => { Self::len() } }"),
    ("a generic type", "len", "pub struct ‹+T=T#@b›<X>(X); impl ‹T=T#@b›<u8> { pub fn ‹+len=impl#[`T<u8>`]len().@b›(&self) {} }", "macro_rules! m { () => { T::len() } }"),
    ("a trait in a module", "len", "pub mod m { pub trait ‹+T=m/T#@b› { fn ‹+len=m/T#len().@b›(&self); } }", "macro_rules! m { () => { T::len() } }"),
    ("a type imported by `self`", "len", METHOD, "use b::T::{self as Other}; #[cfg(windows)] fn run() { Other::len() }"),
    ("another name for what cannot be told", "len", METHOD, "type Other = <X as Make>::Out; #[cfg(windows)] fn run() { Other::len() }"),
    ("a name deep in the input of an own macro", "len", LEN, "macro_rules! m { ($($f:tt)*) => {} } mod one { pub fn ‹+len=one/len().@a›() {} } pub fn ‹+run@a›() { m!(x => (‹len=one/len().@a›)) }"),
    ("a local of another function", "len", LEN, "pub struct ‹+Ops=Ops#@a› { ‹+len=Ops#len.@a›: fn() } use b::‹len@b›; pub fn ‹+f@a›() { let ‹+len=› = 1; } pub fn ‹+run@a›() -> Ops { Ops { ‹len=Ops#len.@a› } }"),
    ("an own macro by its path", "len", METHOD, "macro_rules! each { ($e:expr) => {} } pub fn ‹+run@a›() { crate::each!(y.‹len=S#len().@core›()) }"),
    ("a method in an item written out twice", "len", METHOD, "#[duplicate_item(T; [A]; [B])] impl X for T { fn ‹+run=T#run().@a›(&self) { self.‹len=A#len().@core›() } }"),
    ("a function of test code another crate's macro writes code into", "len", "#[cfg(test)] mod t { pub fn ‹+len=t/len().@b›() {}\nsuite::cases!(); }", ""),
    ("a function of test code `include!` puts code into", "len", "#[cfg(test)] mod t { pub fn ‹+len=t/len().@b›() {}\ninclude!(concat!(env!(\"OUT_DIR\"), \"/cases.rs\")); }", ""),
    ("a method of a stand-in for tests", "len", METHOD, "#[cfg(test)] mod fake { pub struct ‹+Fake=fake/Fake#@a›; impl ‹Fake=fake/Fake#@a› { pub fn ‹+len=fake/impl#[Fake]len().@a›(&self) {} } } pub fn ‹+run@a›() { make().‹len=fake/impl#[Fake]len().@a›() }"),
];

const UNUSED: [Case; 19] = [
    ("a binding in a macro body", "len", LEN, "macro_rules! m { () => { let len = 1; } }"),
    ("a first line for the shell", "len", LEN, "#!/usr/bin/env run\nfn ‹+len@a›() {} pub fn ‹+run@a›() { ‹len@a›() }"),
    ("a word of rustdoc's", "hidden", "pub fn ‹+hidden@b›() {}", "#[doc(hidden)] pub fn ‹+run@a›() {}"),
    ("a word of serde's", "flatten", "pub fn ‹+flatten@b›() {}", "#[derive(S)] struct ‹+S=S#@a› { #[serde(flatten)] ‹+n=S#n.@a›: u8 }"),
    ("a name alone in brackets", "len", LEN, "fn ‹+len@a›() {} pub fn ‹+run@a›() { drop(vec![‹len@a›]) }"),
    ("a path in the input of another macro", "len", LEN, "mod m { pub fn ‹+len=m/len().@a›() {} } pub fn ‹+run@a›() { ext::select!(x = m::‹len=m/len().@a›() => ‹x=›) }"),
    ("a field with a value in a macro", "len", LEN, "pub struct ‹+Ops=Ops#@a› { ‹+len=Ops#len.@a›: fn() } pub fn ‹+run@a›() { drop(vec![Ops { ‹len=Ops#len.@a›: todo!() }]) }"),
    ("a value of a field in a macro", "len", LEN, "pub struct ‹+Ops=Ops#@a› { ‹+f=Ops#f.@a›: fn() } fn ‹+len@a›() {} pub fn ‹+run@a›() { drop(vec![Ops { ‹f=Ops#f.@a›: ‹len@a› }]) }"),
    ("a struct that holds itself", "Node", "pub struct ‹+Node=Node#@b› { ‹+next=Node#next.@b›: Option<Box<‹Node=Node#@b›>> }", ""),
    ("an enum that holds itself", "Tree", "pub enum ‹+Tree=Tree#@b› { ‹+Leaf=Tree#Leaf#@b›, ‹+Node=Tree#Node#@b›(Box<‹Tree=Tree#@b›>) }", ""),
    ("a union that points to itself", "Cell", "pub union ‹+Cell=Cell#@b› { ‹+next=Cell#next.@b›: *const ‹Cell=Cell#@b› }", ""),
    ("a parameter of a constructor", "len", LEN, "pub struct ‹+Ops=Ops#@a› { ‹+len=Ops#len.@a›: fn() } impl ‹Ops=Ops#@a› { pub fn ‹+new=impl#[Ops]new().@a›(‹+len=›: fn()) -> Self { Self { ‹len=Ops#len.@a› } } }"),
    ("an item after one a macro sees", "len", "#[tool] mod m {}\npub fn ‹+len@b›() {}", ""),
    ("a macro handed a name", "len", "pub fn ‹+len@b›() {}\nsuite::cases!(other);", ""),
    ("production beside a test module whose macro writes unseen code", "len", "pub fn ‹+len@b›() {}\n#[cfg(test)] mod t { suite::cases!(); }", ""),
    ("production beside generated tables", "len", "pub fn ‹+len@b›() {}\ninclude!(concat!(env!(\"OUT_DIR\"), \"/tables.rs\"));", ""),
    ("an own macro without input", "len", "macro_rules! cases { () => {} }\npub fn ‹+len@b›() {}\ncases!();", ""),
    ("an attribute that changes nothing", "len", "#[tracing::instrument] pub fn ‹+len@b›() {}", ""),
    ("a method that calls itself", "len", "pub struct ‹+T=T#@b›; impl ‹T=T#@b› { pub fn ‹+len=impl#[T]len().@b›(&self) { self.‹len=impl#[T]len().@b›() } }", ""),
];

const TESTED: [Case; 1] = [
    ("a variant only tests build", "Shape", "pub enum ‹+Shape=Shape#@b› { ‹+Round=Shape#Round#@b› }", "#[cfg(test)] mod t { use b::‹Shape=Shape#@b›::*; #[test] fn ‹+t@a›() { drop(‹Round=Shape#Round#@b›) } }"),
];

#[test]
fn what_may_be_used_stays_open() {
    for (what, name, b, a) in OPEN {
        assert_eq!(verdict(name, b, a), Verdict::Unclear, "{what}");
    }
}

#[test]
fn what_nothing_uses_is_found() {
    for (what, name, b, a) in UNUSED {
        assert_eq!(verdict(name, b, a), Verdict::Nobody, "{what}");
    }
}

#[test]
fn what_only_tests_use_is_found() {
    for (what, name, b, a) in TESTED {
        assert_eq!(verdict(name, b, a), Verdict::Tests, "{what}");
    }
}

#[test]
fn a_use_in_a_file_that_is_not_analysed_is_explained() {
    let mut code = indexed(&[
        ("b/src/lib.rs", LEN),
        (
            "a/src/lib.rs",
            "pub fn ‹+run@a›() { gen::‹len=gen/len().@a›() }",
        ),
        ("a/out.rs", "pub fn ‹+len=gen/len().@a›() {}"),
    ]);
    code.parsed.truncate(2);
    assert_eq!(verdict_on(&code, "len"), Verdict::Nobody);
}

#[test]
fn what_syn_steps_over_belongs_to_its_file() {
    let safe = "unsafe extern \"C\" { pub safe fn ‹+abs@a›(n: ‹T=T#@b›) -> i32; }";
    let files = [
        ("b/src/lib.rs", "pub struct ‹+T=T#@b›;"),
        ("a/tests/it.rs", safe),
        ("a/src/main.rs", ""),
    ];
    assert_eq!(verdict_on(&indexed(&files), "T"), Verdict::Tests);
}
