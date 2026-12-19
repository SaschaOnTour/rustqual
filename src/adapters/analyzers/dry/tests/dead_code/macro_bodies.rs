//! What the body of a `macro_rules!` names: a use where the macro is invoked,
//! read with placeholders for the metavariables.

use super::value_uses::check;
use super::*;

#[test]
fn a_value_in_the_body_of_an_invoked_macro_is_a_use() {
    for body in [
        "() => { [work as fn()] }",
        "($x:expr) => { take($x, work) }",
        "($x:expr) => { let f: fn() = work; f($x) }",
        "($($x:expr),* $(,)?) => { [$(take($x, work)),*] }",
        "($($x:expr)*) => { $(let f: fn() = $crate::work; f($x);)* }",
        "($($x:expr),+) => { let f: fn() = work; g($($x),+); }",
        "($v:vis $n:ident) => { $v fn $n() { let f: fn() = work; } }",
        "($l:lifetime) => { fn a<$l>(x: &$l u8) { let f: fn() = work; } }",
        "($b:block) => { if true $b else { each(work) } }",
        "($i:item) => { $i fn a() { each(work) } }",
        "($f:path) => { work($f) } ; () => {}",
        // It does not read as Rust, but the call shows.
        "($($x:tt)*) => { struct S $($x)* ; work() }",
    ] {
        let code = format!("fn work() {{}} macro_rules! t {{ {body} }} fn main() {{ t!(1); }}");
        check(&[&code], None);
    }
}

#[test]
fn a_macro_invoked_through_its_crate_keeps_its_functions_alive() {
    for (definition, invocation) in [
        ("() => { work() }", "base::run!()"),
        ("() => { [work as fn()] }", "base::run!()"),
        ("($f:path) => { $f() }", "base::run!(work)"),
    ] {
        let code = format!(
            "pub fn work() {{}} macro_rules! run {{ {definition}; }} fn main() {{ {invocation}; }}"
        );
        check(&[&code], None);
    }
}

#[test]
fn a_local_or_a_parameter_of_a_macro_body_keeps_nothing_alive() {
    for body in [
        "($work:expr) => { take($work) }",
        "($work:expr) => { let x = $work; x }",
        "($x:expr) => { let work = $x; take(work) }",
        "($t:ty) => { fn a(work: $t) -> u8 { take(work) } }",
        "($($x:expr),*) => { for work in [$($x),*] { take(work) } }",
        "($x:expr) => { $x.work }",
    ] {
        let code = format!("fn work() {{}} macro_rules! t {{ {body} }} fn main() {{ t!(1); }}");
        check(&[&code], Some(DeadCodeKind::Uncalled));
    }
}

#[test]
fn what_a_macro_names_in_a_test_it_writes_is_a_test_use() {
    check(
        &[
            "fn work() {} macro_rules! t { ($n:ident) => { #[test] fn $n() { work(); } }; } t!(a); \
             fn main() {}",
        ],
        Some(DeadCodeKind::TestOnly),
    );
}

#[test]
fn a_test_uses_what_the_macro_it_invokes_names() {
    check(
        &[
            "fn work() {} macro_rules! run { ($f:path) => { [$f] }; } \
             macro_rules! m { () => { run!(work) }; } fn main() {} #[test] fn t() { m!(); }",
            "fn work() {} use crate::work as w; macro_rules! run { ($f:path) => { [$f] }; } \
             macro_rules! m { () => { run!(w) }; } fn main() {} #[test] fn t() { m!(); }",
        ],
        Some(DeadCodeKind::TestOnly),
    );
}

#[test]
fn a_value_handed_to_an_own_macro_is_not_followed_known_limit() {
    // `work` is in use, so the finding is wrong: what becomes of a bare name an
    // own macro is given is followed for calls only.
    check(
        &["fn work() {} macro_rules! t { ($f:path) => { [$f] } } fn main() { t!(work); }"],
        Some(DeadCodeKind::Uncalled),
    );
}

#[test]
fn a_macro_nobody_seems_to_invoke_keeps_alive_what_it_names() {
    // The invocation may be where the walk cannot see it, and rustc reports an
    // unused macro itself.
    check(
        &[
            "fn work() {} macro_rules! unused { () => { work() }; } fn main() {}",
            "struct S; impl S { fn work(&self) {} } macro_rules! unused { ($s:expr) => { $s.work() }; } \
             fn main() { let _ = S; }",
        ],
        None,
    );
}

#[test]
fn write_calls_write_fmt() {
    let of = |call: &str| {
        detect_unmarked(&format!(
            "struct S; impl S {{ fn write_fmt(&mut self, a: Arguments) {{}} }} \
             fn main() {{ {call} }}"
        ))
    };
    assert!(of("write!(S, \"x\");").is_empty());
    assert!(of("std::writeln!(S, \"x\");").is_empty());
    assert_eq!(of("format!(\"x\");").len(), 1);
}
