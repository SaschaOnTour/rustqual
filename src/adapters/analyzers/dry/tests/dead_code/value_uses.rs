//! A function used as a value, never called by name: `let f: fn() = work;`.
//! rustc counts that as a use. What it must not be confused with is a local
//! that happens to share the function's name. What macros do to the question
//! is in `value_uses_in_macros`.

use super::*;

/// Report every case whose `work` is not judged `expected` (`None`: alive).
/// The label is the code itself.
pub(super) fn check(cases: &[&str], expected: Option<DeadCodeKind>) {
    let expected = expected.map(|kind| format!("{kind:?}"));
    let wrong: Vec<String> = cases
        .iter()
        .map(|code| {
            let judged = detect_unmarked(code)
                .into_iter()
                .find(|w| w.function_name() == "work")
                .map(|w| format!("{:?}", w.kind));
            (code, judged)
        })
        .filter(|(_, judged)| *judged != expected)
        .map(|(code, judged)| format!("{judged:?}: {code}"))
        .collect();
    assert!(
        wrong.is_empty(),
        "expected {expected:?}\n{}",
        wrong.join("\n")
    );
}

#[test]
fn a_function_used_as_a_value_is_not_dead() {
    check(
        &[
            "fn work() {} fn main() { let f: fn() = work; f(); }",
            "fn work() {} fn pick() -> fn() { work } fn main() { pick()(); }",
            "fn work() {} fn main() { drop(|| -> fn() { return work; }); }",
            "fn work() {} static T: [fn(); 1] = [work]; fn main() { T[0](); }",
            "fn work() {} fn main() { let t = (work, 1); (t.0)(); }",
            "fn work() {} fn main() { let a = work as usize; }",
            "fn work() {} fn main() { let mut s = S::new(); s.f = work; }",
            "fn work() {} fn main() { let f: fn() = match 1 { _ => work }; }",
            "fn work() {} fn main() { match (work, 1) { _ => {} } }",
            "fn work() {} fn main() { let f: fn() = if x() { work } else { main }; }",
            "fn work() {} fn main() { while x() { let f: fn() = work; } }",
            "fn work() {} fn main() { for _ in 0..1 { let f: fn() = work; } }",
            "mod m { pub fn work() {} } fn main() { let f: fn() = m::work; }",
            "struct S; impl S { fn work() {} } fn main() { let f: fn() = S::work; }",
            "fn work() {} fn main() { take::<{ let f: fn() = work; 1 }>(); }",
            // On the left of an assignment, where only the place is no use.
            "fn work() {} fn main() { t[work()] = 2; }",
            "fn work() {} fn main() { *work() = 2; }",
            "fn work() {} fn main() { work().x = 2; }",
            "mod m { pub fn work() {} } use m::work as w; fn main() { let f: fn() = w; }",
            "mod inner { pub fn work() {} } mod Facade { pub use crate::inner::work as run; } \
             fn main() { let f: fn() = Facade::run; }",
        ],
        None,
    );
}

#[test]
fn a_local_shadows_the_function_only_where_it_is_in_scope() {
    check(
        &[
            // Not yet bound.
            "fn work() {} fn main() { let work: fn() = work; }",
            "fn work() {} fn main() { let Some(work) = o() else { let f: fn() = work; return; }; }",
            "fn work() {} fn main() { if let Some(work) = Some::<fn()>({ work }) {} }",
            "fn work() {} fn main() { for work in [work] {} }",
            // No longer bound.
            "fn work() {} fn main() { { let work = 1; } let f: fn() = work; }",
            "fn work() {} fn main() { let f: fn() = if let Some(work) = o() { main } else { work }; }",
            "fn work() {} fn main() { while let Some(work) = o() {} let f: fn() = work; }",
            "fn work() {} fn main() { for work in 0..1 {} let f: fn() = work; }",
            "fn work() {} fn main() { let f: fn() = match o() { Some(work) => main, None => work }; }",
            "fn work() {} fn main() { let g = |work: u8| 1; let f: fn() = work; }",
            "fn work() {} fn main() { fn inner(work: u8) {} let f: fn() = work; }",
            "fn work() {} fn other(work: u8) {} fn main() { let f: fn() = work; }",
            "fn work() {} struct S; impl S { fn a(work: u8) {} fn b() -> fn() { work } } fn main() {}",
            "fn work() {} trait T { fn a(work: u8) {} fn b() -> fn() { work } } fn main() {}",
            "extern \"C\" { fn reg(work: i32); } fn work() {} static T: [fn(); 1] = [work]; fn main() {}",
            // An item does not see the locals around it.
            "mod m { pub fn work() {} } fn main() { let work = 1; \
             fn inner() -> fn() { use crate::m::work; work } }",
            "mod m { pub fn work() {} } struct S; fn main() { let work = 1; \
             impl S { fn b() -> fn() { use crate::m::work; work } } }",
            "mod m { pub fn work() {} } fn main() { let work = 1; \
             trait T { fn b() -> fn() { use crate::m::work; work } } }",
            "fn main() { let work = 1; mod m { fn work() {} pub static T: [fn(); 1] = [work]; } }",
            // A qualified path is never a local, whatever its segments are called.
            "mod m { pub fn work() {} } fn main() { let work = 1; let f: fn() = m::work; }",
            "mod m { pub fn work() {} } fn main() { let m = 1; let f: fn() = m::work; }",
            // Bound in the test build only: production still sees the function.
            "fn work() {} fn main() { #[cfg(test)] let work: fn() = other; let f: fn() = work; }",
            "fn work() {} fn run(#[cfg(test)] work: fn()) { let f: fn() = work; } fn main() {}",
        ],
        None,
    );
}

#[test]
fn a_local_sharing_the_functions_name_keeps_nothing_alive() {
    check(
        &[
            "fn work() {} fn main() { let work = 1; let x = work; }",
            "fn work() {} fn main() { let work = 1; let other = 2; let x = work; }",
            "fn work() {} fn main() { let (a, Some(work)) = p() else { return }; let x = work; }",
            "fn work() {} fn main() { if let all @ Some(work) = o() { let x = work; } }",
            "fn work() {} fn main() { let work = 1; fn inner() {} let x = work; }",
            "fn work() {} fn id(work: u8) -> u8 { work } fn main() {}",
            "fn work() {} struct S; impl S { fn id(&self, work: u8) -> u8 { work } } fn main() {}",
            "fn work() {} trait T { fn id(work: u8) -> u8 { work } } fn main() {}",
            "fn work() {} fn main() { let g = |work: u8| work; }",
            "fn work() {} fn main() { for work in 0..1 { let x = work; } }",
            "fn work() {} fn main() { let x = match o() { Some(work) => work, None => 1 }; }",
            "fn work() {} fn main() { match o() { Some(work) if work == 1 => {} _ => {} } }",
            "fn work() {} fn main() { if let Some(work) = o() { let x = work; } }",
            "fn work() {} fn main() { if let Some(work) = o() && work == 1 { let x = work; } }",
            "fn work() {} fn main() { while let Some(work) = o() { let x = work; } }",
            "fn work() {} fn main() { let work = 1; let g = || work; }",
            "fn work() {} fn main() { #[cfg(test)] let work = 1; #[cfg(test)] let x = work; }",
            // In the positions that count as a call.
            "fn work() {} fn main() { let work = 1; drop(work); }",
            "fn work() {} fn main() { let work = 1; drop(&work); }",
            "fn work() {} fn main() { let work = 1; o().set(work); }",
            "fn work() {} struct X { work: u8 } fn main() { let work = 1; let x = X { work }; }",
            "fn work() {} fn main() { let work = || 1; work(); }",
            "fn work() {} fn main() { let work = 1; println!(\"{}\", id(work)); }",
        ],
        Some(DeadCodeKind::Uncalled),
    );
}

#[test]
fn a_value_use_in_test_code_is_a_test_use() {
    check(
        &[
            "fn work() {} fn main() {} \
             #[cfg(test)] mod t { #[test] fn t() { let f: fn() = super::work; } }",
            "struct S; impl S { fn work() {} } fn main() {} \
             #[cfg(test)] mod t { #[test] fn t() { let f: fn() = super::S::work; } }",
            "mod m { pub fn work() {} } fn main() {} \
             #[cfg(test)] mod t { use crate::m::work as w; #[test] fn t() { let f: fn() = w; } }",
            "fn work() {} fn main() { #[cfg(test)] let f: fn() = work; }",
            "const fn work() -> usize { 1 } fn main() {} \
             struct S { #[cfg(test)] a: [u8; { let f: fn() -> usize = work; 1 }] }",
        ],
        Some(DeadCodeKind::TestOnly),
    );
}

#[test]
fn a_foreign_parameter_does_not_hide_a_function_of_another_file() {
    let parsed = parse2(
        "src/a.rs",
        "extern \"C\" { pub fn reg(work: i32); }",
        "src/b.rs",
        "fn work() {} static T: [fn(); 1] = [work]; fn main() { T[0](); }",
    );
    let found = dead_code_warnings(&parsed);
    assert!(
        !found.iter().any(|w| w.function_name() == "work"),
        "{found:?}"
    );
}

#[test]
fn an_item_nearer_than_the_local_is_the_function() {
    check(
        &[
            "mod m { pub fn work() {} } fn main() { let work = 1; { use crate::m::work; let f: fn() = work; } }",
            "mod m { pub fn work() {} } fn main() { let work = 1; { use crate::m::work; work(); } }",
            "fn main() { let work = 1; { fn work() {} let f: fn() = work; } }",
            "fn run(work: u8) { fn work() {} work() } fn main() {}",
            "mod m { pub fn work() {} } fn main() { let run = 1; { use crate::m::work as run; run(); } }",
            "mod m { pub fn work() {} } fn main() { let work = 1; { use crate::m::*; work(); } }",
        ],
        None,
    );
    // A `let` is nearer than an item of the same block, wherever that stands.
    check(
        &[
            "fn main() { let work = 1; let x = work; fn work() {} }",
            "fn work() {} fn main() { use m::*; let work = 1; let x = work; }",
        ],
        Some(DeadCodeKind::Uncalled),
    );
}

#[test]
fn a_local_that_may_not_exist_hides_no_function() {
    check(
        &[
            "fn work() {} fn main() { #[cfg(windows)] let work = other; work(); }",
            "fn work() {} fn main() { #[cfg(any(test, unix))] let work = other; let f = work; }",
            "fn work() {} fn run(#[cfg(unix)] work: fn()) { work(); } fn main() {}",
        ],
        None,
    );
    check(
        &["fn work() {} fn main() { #[cfg(all(test, unix))] let work = 2; #[cfg(test)] let x = work; }"],
        Some(DeadCodeKind::TestOnly),
    );
    // With a certain local behind it, it makes no difference.
    check(
        &[
            "fn work() {} fn main() { let work = 1; #[cfg(unix)] let work = 2; let x = work; }",
            "fn work() {} fn main() { #[cfg(test)] let work = 2; #[cfg(test)] let x = work; }",
            // The doubt is about that one binding, not the next.
            "fn work() {} fn main() { #[cfg(unix)] let a = 2; for work in xs() { let x = work; } }",
        ],
        Some(DeadCodeKind::Uncalled),
    );
}

#[test]
fn a_method_is_called_whatever_the_locals_are_named() {
    check(
        &[
            "struct S; impl S { fn work(&self) {} } fn main() { let work = 1; S.work(); }",
            "struct S; impl S { fn work(&self) {} } fn main() { let work = 1; log!(\"{}\", S.work()); }",
            // Where the tokens read as nothing, `work(` may still be a method.
            "struct S; impl S { fn work(&self) {} } fn main() { let work = 1; routes! { GET \"/x\" s.work() } }",
        ],
        None,
    );
}

#[test]
fn a_fixture_named_by_a_test_parameter_is_used_by_the_test() {
    check(
        &[
            "fn work() {} fn main() {} #[rstest::rstest] fn t(work: u8) { run(work); }",
            "fn work() {} fn main() {} #[fixture] fn other(work: u8) -> u8 { work }",
        ],
        Some(DeadCodeKind::TestOnly),
    );
}
