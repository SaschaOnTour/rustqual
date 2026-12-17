//! A function name inside a macro invocation: used as a value, bound as a
//! local, or only spelled. rustqual does not expand macros, so this is decided
//! by the shape of what the macro receives.

use super::value_uses::check;
use super::*;

#[test]
fn a_value_inside_a_macro_is_a_use() {
    check(
        &[
            "fn work() {} fn main() { let v: Vec<fn()> = vec![work]; }",
            "fn work() {} fn main() { let v: Vec<fn()> = std::vec![work]; }",
            "fn work() {} fn main() { let v: Vec<fn()> = vec![work; 3]; }",
            "fn work() {} fn main() { assert_eq!(pick() as usize, work as usize); }",
            "fn work() {} fn main() { run!(|| { let f: fn() = work; f() }); }",
            "fn work() {} fn main() { run! { let f: fn() = work; f(); } }",
            "fn work() {} fn main() { run! { other(); work } }",
            "fn work() {} fn main() { set!(f = work as fn()); }",
            "fn work() {} thread_local! { static T: Cell<fn()> = const { Cell::new(work) }; } fn main() {}",
            "fn work() {} fn main() { let b = matches!(work, _); }",
            "fn work() {} fn main() { let b = matches!(o(), Some(x) if x == work); }",
            "fn work() {} fn main() { let b = matches!(o(), Some(x) | Ok(x) if x == work,); }",
        ],
        None,
    );
}

#[test]
fn what_a_macro_binds_does_not_outlive_it() {
    check(
        &[
            "fn work() {} fn main() { check!(let Some(work) = o()); let f: fn() = work; }",
            "fn work() {} fn main() { let b = matches!(o(), Some(work)); let f: fn() = work; }",
            "fn work() {} fn main() { run! { let work = 1; } let f: fn() = work; }",
        ],
        None,
    );
}

#[test]
fn a_name_a_macro_only_spells_or_binds_keeps_nothing_alive() {
    check(
        &[
            // The workspace's own macros can be read: this one only spells.
            "macro_rules! name_of { ($f:ident) => { stringify!($f) }; } \
             fn work() {} fn main() { let n = name_of!(work); }",
            // A format argument's or log field's name.
            "fn work() {} fn main() { println!(\"{work}\", work = 3); }",
            "fn work() {} fn main() { info!(work.code = 3, \"done\"); }",
            "fn work() {} fn main() { let s = stringify!(work + 1); }",
            "fn work() {} fn main() { let t = quote! { let x = work + 1; }; }",
            // A local, outside the macro or inside it.
            "fn work() {} fn main() { let work = 1; let v = vec![work]; }",
            "fn work() {} fn main() { run! { let work = 1; let x = work + 1; } }",
            "fn work() {} fn main() { let b = matches!(o(), (work, _)); }",
            "fn work() {} fn main() { let b = matches!(o(), (work, _) if work == 1); }",
        ],
        Some(DeadCodeKind::Uncalled),
    );
}

#[test]
fn a_name_handed_to_a_foreign_macro_is_a_use() {
    // What a macro from another crate does with it cannot be read, and calling
    // a function in use dead is the worse mistake.
    check(
        &[
            "fn work() {} criterion_group!(benches, work); fn main() {}",
            "fn work() {} criterion_group! { name = b; config = c(); targets = other, work } fn main() {}",
            "fn work() {} static T: M = phf_map! { \"a\" => work, \"b\" => other }; fn main() {}",
            "mod m { pub fn work() {} } static T: M = phf_map! { \"a\" => m::work }; fn main() {}",
            "fn work() {} lazy_static! { static ref T: Vec<fn()> = vec![work]; } fn main() {}",
            "fn work() {} fn main() { dispatch! { peek(any); 'a' => work, _ => fail } }",
            "fn work() {} fn app() { rsx! { button { class: \"x\", onclick: work, Icon {} } } } fn main() {}",
        ],
        None,
    );
}

#[test]
fn a_name_that_is_no_value_in_a_foreign_macros_syntax_keeps_nothing_alive() {
    check(
        &[
            "fn work() {} fn app() { rsx! { div { work: \"x\", Icon {} } } } fn main() {}",
            "fn work() {} fn app() { rsx! { work { class: \"x\", Icon {} } } } fn main() {}",
            "fn work() {} static T: M = phf_map! { \"a\" => x.work }; fn main() {}",
            // Bound by the macro's own syntax, or by the code around it.
            "fn work() {} fn app() { html! { <ul> for work in xs { {work} } </ul> } } fn main() {}",
            "fn work() {} fn main() { let work = 1; let t = phf_map! { \"a\" => work }; }",
        ],
        Some(DeadCodeKind::Uncalled),
    );
}

#[test]
fn a_value_in_the_workspaces_own_macro_body_is_not_read_known_limit() {
    // What a `macro_rules!` body names counts only once the macro is invoked,
    // and that is not resolved for values (nor for calls, see #54). Counting
    // the definition alone would keep whatever an unused macro names alive.
    check(
        &[
            "fn work() {} macro_rules! t { () => { [work as fn()] } } fn main() { t!(); }",
            "fn work() {} macro_rules! t { ($f:path) => { [$f] } } fn main() { t!(work); }",
        ],
        Some(DeadCodeKind::Uncalled),
    );
}
