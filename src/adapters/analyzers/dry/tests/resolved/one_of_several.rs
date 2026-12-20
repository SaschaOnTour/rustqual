//! The index has one meaning for each place: that in one build, in one crate,
//! of one expansion. Where there may be others, it explains nothing.

use super::{indexed, verdict, verdict_on, Verdict};

const LEN: &str = "pub fn ‹+len@b›() {}";
const METHOD: &str =
    "pub struct ‹+T=T#@b›; impl ‹T=T#@b› { pub fn ‹+len=impl#[T]len().@b›(&self) {} }";

#[test]
fn production_that_seems_to_call_test_code_means_something_else() {
    // `make` is another function in a test build; `cfg` stands nowhere near.
    let a = "#[cfg(test)] mod fake { pub fn ‹+len=fake/len().@a›() {} }
        pub fn ‹+run@a›() { make().‹len=fake/len().@a›() }";
    assert_eq!(verdict("len", LEN, a), Verdict::Unclear);
    let a_test = "#[cfg(test)] mod fake { pub fn ‹+len=fake/len().@a›() {} fn ‹+t@a›() { ‹len=fake/len().@a›() } }";
    assert_eq!(verdict("len", LEN, a_test), Verdict::Nobody);
}

#[test]
fn a_name_handed_to_a_macro_may_stand_for_several() {
    for a in [
        "macro_rules! m { ($f:ident) => { pub fn $f() { b::$f() } } } m!(‹+len@a›);",
        "macro_rules! m { ($f:ident) => { one::$f(); b::$f() } } mod one { pub fn ‹+len=one/len().@a›() {} }
         pub fn ‹+run@a›() { m!(‹len=one/len().@a›) }",
        "enum ‹+Kind=Kind#@a› { ‹+A=Kind#A#@a› } pub fn ‹+run@a›() { assert!(ext::each!(‹len=one/len().@x›)) }",
        "#[delegate(‹len=one/len().@x›)] pub fn ‹+run@a›() {}",
    ] {
        assert_eq!(verdict("len", LEN, a), Verdict::Unclear, "{a}");
    }
    let std_macro =
        "fn ‹+len@a›() {} pub fn ‹+run@a›() { assert_eq!(‹len@a›(), format!(\"{}\", ‹len@a›())) }";
    assert_eq!(verdict("len", LEN, std_macro), Verdict::Nobody);
    let member = "pub fn ‹+run@a›() { ext::select!(x = y.‹len=S#len().@core›() => ‹x=›) }";
    assert_eq!(verdict("len", METHOD, member), Verdict::Nobody);
    let own = format!(
        "macro_rules! each {{ ($e:expr) => {{}} }} {}",
        member.replace("ext::select", "each")
    );
    assert_eq!(verdict("len", METHOD, &own), Verdict::Unclear);
    let used = "pub fn ‹+run@a›() { ext::each!(b::‹len@b›()) }";
    assert_eq!(verdict("len", LEN, used), Verdict::Production);
}

#[test]
fn a_field_in_shorthand_may_hold_a_function() {
    let ops = "pub struct ‹+Ops=Ops#@a› { ‹+len=Ops#len.@a›: fn() }";
    for (body, expected) in [
        (
            "use b::‹len@b›; drop(Ops { ‹len=Ops#len.@a› })",
            Verdict::Unclear,
        ),
        (
            "use b::‹len@b›; drop(vec![Ops { ‹len=Ops#len.@a› }])",
            Verdict::Unclear,
        ),
        (
            "let ‹+len=› = make(); drop(Ops { ‹len=Ops#len.@a› })",
            Verdict::Nobody,
        ),
        (
            "let ‹+len=› = make(); drop(vec![Ops { ‹len=Ops#len.@a› }])",
            Verdict::Nobody,
        ),
        (
            "if let Some((‹+len=›, _)) = make() { drop(Ops { ‹len=Ops#len.@a› }) }",
            Verdict::Nobody,
        ),
        ("drop(Ops { ‹len=Ops#len.@a›: todo!() })", Verdict::Nobody),
    ] {
        let a = format!("{ops} pub fn ‹+run@a›() {{ {body} }}");
        assert_eq!(verdict("len", LEN, &a), expected, "{body}");
    }
    let parameter =
        format!("{ops} pub fn ‹+run@a›(‹+len=›: fn()) -> Ops {{ Ops {{ ‹len=Ops#len.@a› }} }}");
    assert_eq!(verdict("len", LEN, &parameter), Verdict::Nobody);
}

#[test]
fn a_file_of_two_crates_explains_nothing() {
    let main =
        "mod proto; mod io { pub fn ‹+send=io/send().@main›() {} } fn main() { proto::run() }";
    let proto = "pub fn ‹+run@b›() { crate::io::‹send=io/send().@b›() }";
    let files = |lib| {
        [
            ("src/main.rs", main),
            ("src/lib.rs", lib),
            ("src/proto.rs", proto),
        ]
    };
    let io = "pub mod io { pub fn ‹+send=io/send().@b›() {} }";
    let shared = indexed(&files(&format!("mod proto; {io}")));
    assert_eq!(verdict_on(&shared, "send"), Verdict::Unclear);
    let of_one = indexed(&[
        (
            "src/main.rs",
            "mod io { pub fn ‹+send=io/send().@main›() {} } fn main() {}",
        ),
        ("src/lib.rs", &format!("mod proto; {io}")),
        ("src/proto.rs", proto),
    ]);
    assert_eq!(verdict_on(&of_one, "send"), Verdict::Nobody);
}

#[test]
fn one_symbol_for_two_declarations_tells_nothing() {
    let nested = "pub fn ‹+outer@b›() {}\nfn ‹+walk@b›() {\n fn ‹+walk@b›() {}\n ‹walk@b›() }";
    assert_eq!(verdict("walk", nested, ""), Verdict::Unclear);
}

#[test]
fn a_file_at_two_places_of_one_crate_explains_nothing() {
    let driver = "pub fn ‹+read=a/driver/read().@b›() { super::‹settle=b/settle().@b›() }";
    let lib = |second: &str| {
        format!(
            "#[path = \".\"] pub mod a {{ pub mod driver; pub fn ‹+settle=a/settle().@b›() {{}} }}\n\
             #[path = \".\"] pub mod b {{ {second} pub fn ‹+settle=b/settle().@b›() {{}} }}"
        )
    };
    for (second, expected) in [("pub mod driver;", Verdict::Unclear), ("", Verdict::Nobody)] {
        let code = indexed(&[("src/lib.rs", &lib(second)), ("src/driver.rs", driver)]);
        assert_eq!(verdict_on(&code, "settle"), expected, "{second}");
    }
}

#[test]
fn an_item_written_out_several_times_means_several_things() {
    for a in [
        "#[duplicate_item(T; [A]; [B])] impl X for T { fn ‹+run=T#run().@a›(&self) { self.‹len=A#len().@a›() } }",
        "#[duplicate::duplicate_item(T; [A]; [B])] impl X for T { fn ‹+run=T#run().@a›(&self) { self.‹len=A#len().@a›() } }",
        "pub fn ‹+run@a›() { for_both!(n, v => v.‹len=A#len().@core›()); }",
    ] {
        assert_eq!(verdict("len", METHOD, a), Verdict::Unclear, "{a}");
    }
    let other = "#[async_trait] impl X for T { fn ‹+run=T#run().@a›(&self) { self.‹len=A#len().@core›() } }";
    assert_eq!(verdict("len", METHOD, other), Verdict::Nobody);
}
