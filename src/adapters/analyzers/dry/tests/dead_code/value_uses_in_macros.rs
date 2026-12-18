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
            "mod m { pub fn work() {} } use m::work as w; fn main() { let v = vec![w]; }",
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
            "macro_rules! name_of { ($e:expr) => { stringify!($e) }; } \
             fn work() {} fn main() { let n = name_of!((work)); }",
            "macro_rules! name { ($k:literal => $v:ident) => { stringify!($v) } } \
             fn work() {} fn main() { name!(\"a\" => work); }",
            // A configuration option, not a path.
            "fn work() {} fn main() { let b = cfg!(work); }",
            "fn work() {} fn main() { let b = cfg!(any(work, not(work))); }",
            // A format argument's or log field's name.
            "fn work() {} fn main() { println!(\"{work}\", work = 3); }",
            "fn work() {} fn main() { info!(work.code = 3, \"done\"); }",
            "fn work() {} fn main() { let s = stringify!(work + 1); }",
            "fn work() {} fn main() { let t = quote! { let x = work + 1; }; }",
            // A local, outside the macro or inside it.
            "fn work() {} fn main() { let work = 1; let v = vec![work]; }",
            "fn work() {} fn main() { let work = || true; assert!(work()); }",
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
            "fn work() {} static T: M = phf_map! { \"a\" => work as fn() }; fn main() {}",
            "fn work() {} fn main() { let work = 1; let t = phf_map! { \"a\" => crate::work }; }",
            "fn work() {} fn main() { let t = phf_map! { \"a\" => { { let work = 1; } work } }; }",
            // Its name is also that of a macro the workspace defines elsewhere.
            "#[cfg(test)] mod t { macro_rules! vec { () => { 1 } } } \
             fn work() {} fn main() { let v: Vec<fn()> = std::vec![work]; }",
            "#[cfg(test)] mod t { macro_rules! vec { ($f:ident) => { stringify!($f) } } } \
             fn work() {} fn main() { let v: Vec<fn()> = vec![work]; }",
            "mod m { macro_rules! map { () => { 1 } } } \
             fn work() {} fn main() { let v = ext::map!(work); }",
            "mod m { pub fn work() {} } static T: M = phf_map! { \"a\" => m::work }; fn main() {}",
            "fn work() {} lazy_static! { static ref T: Vec<fn()> = vec![work]; } fn main() {}",
            "fn work() {} fn main() { dispatch! { peek(any); 'a' => work, _ => fail } }",
            "fn work() {} fn app() { rsx! { button { class: \"x\", onclick: work, Icon {} } } } fn main() {}",
            "fn work() {} fn main() { let t = phf_map! { \"a\" => work as usize == 1 }; }",
            "fn work() {} fn main() { routes! { GET \"/y\" => other; POST \"/x\" => work; PUT \"/z\" => other } }",
            // No separator between one value and the next label.
            "fn work() {} fn main() { select! { v = fut => { each(work) } _ = tick() => {} } }",
            "fn work<A, B>() {} parser! { pub fn skip[I](end: P)(I) -> () { work::<Sink, _>(end) } } fn main() {}",
            "fn work() {} fn main() { select! { v = fut => { each(work); } w = tick() => {} else => {} } }",
            "fn work() {} fn main() { cfg_if! { if #[cfg(unix)] { fn a(v: &mut V) { v.push(work); } pub const N: usize = 3; } } }",
            "fn work() {} fn app() { html! { <div>{ work }</div><p class=\"b\"/> } } fn main() {}",
            "mod m { pub fn work() {} } fn app() { view! { <button on:click=m::work class=\"a\">\"x\"</button> } } fn main() {}",
            "fn work() {} fn app() { view! { <button on:click=work>\"x\"</button> } } fn main() {}",
            "fn work() {} fn app() { view! { <button on:click=work class=\"a\">\"x\"</button> } } fn main() {}",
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
            "fn work() {} fn app() { rsx! { work { class: \"x\" } } } fn main() {}",
            "fn work() {} fn app() { view! { <button class=\"a\" work=\"x\">\"y\"</button> } } fn main() {}",
            "fn work() {} static T: M = phf_map! { \"a\" => x.work }; fn main() {}",
            "fn work() {} static T: M = phf_map! { \"a\" => stringify!(work) }; fn main() {}",
            "fn work() {} fn main() { let s = stringify!(vec![work]); }",
            "fn work() {} fn main() { let s = quote!(stringify!(1) + work); }",
            // Bound inside the macro, or by the code around it.
            "fn work() {} fn main() { let t = phf_map! { \"a\" => |work| work }; }",
            "fn work() {} fn main() { let t = phf_map! { \"a\" => { let mut work = 0; work += 1; work } }; }",
            "fn work() {} fn main() { let t = phf_map! { \"a\" => { let (work, _) = o(); work } }; }",
            "fn work() {} fn main() { let work = 1; let t = phf_map! { \"a\" => work }; }",
            "fn work() {} fn main() { let work = |x| x; ext::map! { \"a\" => work(1), @ b }; }",
            "fn work() {} fn main() { select! { Some(work) = fut => {} } }",
            "fn work() {} fn main() { select! { v = fut => { let work = 1; work } _ = tick() => {} } }",
        ],
        Some(DeadCodeKind::Uncalled),
    );
}

#[test]
fn a_macro_of_another_crate_named_like_an_own_one_is_taken_for_it_known_limit() {
    // `work` is in use: `map!` here is the one `ext` exports, not the
    // workspace's. Which definition is in scope is not modelled; only for the
    // standard library's names, known in advance, is the ambiguity resolved.
    check(
        &[
            "mod m { macro_rules! map { ($f:ident) => { stringify!($f) } } } \
           use ext::map; fn work() {} fn main() { let v = map!(work); }",
        ],
        Some(DeadCodeKind::Uncalled),
    );
}

#[test]
fn a_value_an_own_macros_body_uses_is_not_read_known_limit() {
    // Both functions are in use, so the finding is wrong: what an invocation
    // makes of the body, or of a name it is given, is not resolved for values
    // (nor for calls, see #54). Reading the definition alone instead would keep
    // whatever an unused macro names alive.
    check(
        &[
            "fn work() {} macro_rules! t { () => { [work as fn()] } } fn main() { t!(); }",
            "fn work() {} macro_rules! t { ($f:path) => { [$f] } } fn main() { t!(work); }",
        ],
        Some(DeadCodeKind::Uncalled),
    );
}

#[test]
fn a_local_an_own_macro_binds_is_not_seen_known_limit() {
    // rustc sees the local; without expansion it stays unclear what `work` is,
    // and the dead function goes unreported.
    check(
        &[
            "fn work() {} macro_rules! bind { ($n:ident) => { let $n = 1; }; } \
           fn main() { bind!(work); let x = work; }",
        ],
        None,
    );
}

#[test]
fn a_local_outside_a_quotation_hides_nothing_inside_it() {
    check(
        &["fn work() {} fn main() { let work = 1; let t = quote! { foo(work) }; }"],
        None,
    );
}

#[test]
fn an_own_macro_drops_only_what_is_nothing_but_a_name() {
    check(
        &[
            "fn work() {} macro_rules! run { ($e:expr) => { $e } } fn main() { run!([work]); }",
            "fn work() {} macro_rules! run { ($e:expr) => { $e } } fn main() { run!(each(work)); }",
            "fn work() {} macro_rules! tab { ($($k:literal => $v:expr),*) => { [$($v),*] } } \
             fn main() { let t = tab! { \"a\" => Box::new(work) }; }",
        ],
        None,
    );
}
