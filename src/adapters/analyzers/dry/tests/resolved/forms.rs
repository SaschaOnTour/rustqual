//! An open place leaves open only what the name can mean there.

use super::{verdict, Verdict};

const FREE: &str = "pub struct ‹+T=T#@b›; pub fn ‹+len@b›() {}";
const METHOD: &str =
    "pub struct ‹+T=T#@b›; impl ‹T=T#@b› { pub fn ‹+len=impl#[T]len().@b›(&self) {} }";
const VALUE: &str = "pub struct ‹+T=T#@b›; pub const ‹+len=len.@b›: u8 = 1;";

/// The code, then whether `len` stays open as a free function, as a method of
/// `T`, and as a constant.
const PLACES: [(&str, [bool; 3]); 48] = [
    // A text can show a value, nothing else.
    (
        "fn ‹+run@a›() { println!(\"{len}\") }",
        [false, false, true],
    ),
    // Behind a dot stands a member.
    ("fn ‹+run@a›(x: X) { x.len() }", [false, true, false]),
    ("fn ‹+run@a›(x: X) { 0..len() }", [true, false, true]),
    // In a macro what the dot belongs to may stand outside of the group.
    ("macro_rules! m { ($x:expr, $($n:expr),*) => { $x $(.len($n))* } }", [false, true, false]),
    // So in an example, where it is on the line before.
    ("/// ```\n/// T\n///     .len();\n/// ```\nfn ‹+run@a›() {}", [false, true, false]),
    // In an attribute it is a field of the type there.
    ("#[error(\"no {}\", .len.show())] struct ‹+E=E#@a›;", [false, false, false]),
    // Alone or behind a module there is none.
    ("#[cfg(windows)] fn run() { b::len() }", [true, false, true]),
    ("#[cfg(windows)] fn run() { len() }", [true, false, true]),
    // Behind a type it is that type's.
    (
        "#[cfg(windows)] fn run() { T::len() }",
        [false, true, false],
    ),
    (
        "#[cfg(windows)] fn run() { Vec::len() }",
        [false, false, false],
    ),
    (
        "struct ‹+Other=Other#@a›; #[cfg(windows)] fn run() { Other::len() }",
        [false, false, false],
    ),
    ("#[cfg(windows)] fn run() { T::<u8>::len() }", [false, true, false]),
    ("#[cfg(windows)] fn run() { Vec::<Box<u8>>::len() }", [false, false, false]),
    ("#[cfg(windows)] fn run() { <X as Y>::len() }", [true, true, true]),
    // A keyword in front of `<$t>` is no type.
    ("macro_rules! m { ($t:ty) => { match <$t>::len() {} } }", [true, true, true]),
    ("macro_rules! m { ($t:ty) => { return <$t>::len() } }", [true, true, true]),
    ("macro_rules! m { ($t:ty) => { go::<$t>::len() } }", [true, false, true]),
    ("macro_rules! m { () => { $crate::len() } }", [true, false, true]),
    // A macro that gets a signature may call what has that name.
    ("ext::forward! { pub fn len(&self) -> u8; }", [true, true, true]),
    ("ext::forward! { to self.0 { fn len(&self); } }", [true, true, true]),
    ("ext::forward! { fn len(&self) { go(); } }", [false, false, false]),
    ("ext::forward! { trait X: Y { fn len(&self); } }", [false, false, false]),
    ("ext::forward! { extern \"C\" { fn len(); } }", [false, false, false]),
    ("ext::forward! { trait X {} to self.0 { fn len(&self); } }", [true, true, true]),
    ("#[cfg(windows)] trait X { fn len(&self); }", [false, false, false]),
    // A line of an example may open what another one closes.
    ("/// ```\n/// run(|| {\n///   Vec::len();\n/// });\n/// go(T::len(), || {\n/// });\n/// ```\nfn ‹+run@a›() {}", [false, true, false]),
    // Another crate's type is not `T`. Another name for it may be.
    (
        "#[cfg(windows)] fn run() { Foreign::len() }",
        [false, false, false],
    ),
    (
        "type Other = T; #[cfg(windows)] fn run() { Other::len() }",
        [false, true, false],
    ),
    (
        "use b::T as Other; #[cfg(windows)] fn run() { Other::len() }",
        [false, true, false],
    ),
    ("fn ‹+f@a›<X: Make>() { X::len() }", [true, true, true]),
    (
        "impl Make for u8 { type Out = T; } #[cfg(windows)] fn run() { Out::len() }",
        [false, true, false],
    ),
    ("type Other = ext::Args; #[cfg(windows)] fn run() { Other::len() }", [false, false, false]),
    ("type Other = Mid; use b::T as Mid; #[cfg(windows)] fn run() { Other::len() }", [false, true, false]),
    ("use a::b as Other; #[cfg(windows)] fn run() { Other::len() }", [true, false, true]),
    ("type Other = [u8; 2]; #[cfg(windows)] fn run() { Other::len() }", [true, true, true]),
    // A slice is no type of the workspace.
    ("#[cfg(windows)] fn run() { <[X]>::len() }", [false, false, false]),
    ("#[cfg(windows)] fn run() { <T>::len() }", [false, true, false]),
    // Only a type or a module stands in front of `::`.
    ("#[cfg(windows)] fn run() { len::make() }", [false, false, false]),
    ("#[cfg(windows)] fn run() { len::<u8>() }", [true, false, true]),
    // What is no Rust in an example names nothing.
    ("/// ```\n/// <layer — `(<len>)`>\n/// ```\nfn ‹+run@a›() {}", [false, false, false]),
    ("impl Make for T { type Out = Self; } #[cfg(windows)] fn run() { Out::len() }", [true, true, true]),
    // `__Hid` is a type as well.
    ("macro_rules! m { () => { b::__Hid::len() } }", [false, false, false]),
    // Declaring something of that name uses nothing.
    ("#[cfg(windows)] fn len() {}", [false, false, false]),
    // What the workspace's own macros put in front of a lone name is open.
    ("fn ‹+run@a›() { ext::call!(len) }", [true, false, true]),
    (
        "macro_rules! call { ($f:ident) => {} } fn ‹+run@a›() { call!(len) }",
        [true, true, true],
    ),
    ("#[ext(len)] fn ‹+run@a›() {}", [true, false, true]),
    (
        "macro_rules! m { ($t:ty) => { $t::len() } }",
        [true, true, true],
    ),
    // serde names a function by its path.
    (
        "#[derive(S)] struct ‹+S=S#@a› { #[serde(default = \"b::len\")] ‹+n=S#n.@a›: u8 }",
        [true, false, true],
    ),
];

#[test]
fn an_open_place_leaves_open_what_the_name_can_mean_there() {
    for (a, open) in PLACES {
        for (b, is_open) in [FREE, METHOD, VALUE].into_iter().zip(open) {
            let expected = match is_open {
                // An example is a test.
                true if a.starts_with("///") => Verdict::Tests,
                true => Verdict::Unclear,
                false => Verdict::Nobody,
            };
            assert_eq!(verdict("len", b, a), expected, "{a}\n{b}");
        }
    }
}

#[test]
fn serde_names_a_method_by_its_type() {
    for (path, expected) in [
        ("T::len", Verdict::Unclear),
        ("Vec::len", Verdict::Nobody),
        ("len", Verdict::Nobody),
    ] {
        let a = format!("struct ‹+S=S#@a› {{ #[serde(default = \"{path}\")] ‹+n=S#n.@a›: u8 }}");
        assert_eq!(verdict("len", METHOD, &a), expected, "{path}");
    }
}

#[test]
fn a_method_of_an_unknown_type_may_be_that_of_any() {
    // `pin_project!` declares `Pending`, and the index has no name for it.
    let b = "impl Pending { pub fn ‹+len=impl#[_]len().@b›() {} }";
    for (call, expected) in [
        ("Pending::len()", Verdict::Unclear),
        ("p.len()", Verdict::Unclear),
        ("len()", Verdict::Nobody),
    ] {
        let a = format!("pub fn ‹+run@a›() {{ {call}; }}");
        assert_eq!(verdict("len", b, &a), expected, "{call}");
    }
}

#[test]
fn a_word_in_front_of_a_type_declares_it_only_where_it_does() {
    let b = "pub struct ‹+T=T#@b›(u8);";
    for (body, expected) in [
        ("*($p as *const T)", Verdict::Unclear),
        ("&'static T", Verdict::Unclear),
        ("let T(a) = $p;", Verdict::Unclear),
        ("let T::A = $p;", Verdict::Unclear),
        ("let T { a } = $p;", Verdict::Unclear),
        ("struct T;", Verdict::Nobody),
        ("let T = 1;", Verdict::Unclear),
        ("if let T = $p {}", Verdict::Unclear),
        ("const T: u8 = 1;", Verdict::Nobody),
    ] {
        let a = format!("macro_rules! m {{ ($p:expr) => {{ {body} }} }}");
        assert_eq!(verdict("T", b, &a), expected, "{body}");
    }
}

#[test]
fn another_name_at_an_open_place_stands_for_the_item() {
    for (import, expected) in [
        // Only the macro is open: the index knows the import.
        ("pub use b::‹len@b› as ‹__len=len().@b›;", Verdict::Unclear),
        (
            "pub use b::‹len@b› as ‹mid=len().@b›; pub use ‹mid=len().@b› as ‹__len=len().@b›;",
            Verdict::Unclear,
        ),
        ("pub use b::other as __len;", Verdict::Nobody),
    ] {
        let a = format!("{import} macro_rules! m {{ () => {{ $crate::__len() }} }}");
        assert_eq!(verdict("len", FREE, &a), expected, "{import}");
    }
}

#[test]
fn an_underscore_belongs_to_the_name() {
    let b = "pub fn ‹+read_all@b›() {}";
    for (a, expected) in [
        (
            "macro_rules! m { () => { b::read_all() } }",
            Verdict::Unclear,
        ),
        (
            "fn ‹+read_all@a›() {} pub fn ‹+run@a›() { ‹read_all@a›() }",
            Verdict::Nobody,
        ),
    ] {
        assert_eq!(verdict("read_all", b, a), expected, "{a}");
    }
}

#[test]
fn a_member_of_a_type_of_std_is_explained() {
    let a = "pub fn ‹+run@a›() { x.‹len=impl#[`HashMap<K, V>`]len().@std›() }";
    assert_eq!(verdict("len", METHOD, a), Verdict::Nobody);
}

#[test]
fn an_r_at_the_end_of_a_type_stays() {
    let b = "pub struct ‹+Reader=Reader#@b›;";
    let a = "use b::‹Reader=Reader#@b›; macro_rules! m { () => { Reader::new() } }";
    assert_eq!(verdict("Reader", b, a), Verdict::Unclear);
}

#[test]
fn a_raw_name_is_a_name_like_any_other() {
    let b = "pub fn ‹+r#match=`r#match`().@b›() {}";
    for (body, expected) in [("b::r#match()", Verdict::Unclear), ("", Verdict::Nobody)] {
        let a = format!("macro_rules! m {{ () => {{ {body} }} }}");
        assert_eq!(verdict("r#match", b, &a), expected, "{body}");
    }
}
