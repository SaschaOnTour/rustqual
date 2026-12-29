//! The cases of `called_positions` where a macro hands its argument on to
//! another one.

use super::called_positions::PositionCase;

pub(super) const FORWARDED_CASES: &[(PositionCase, &[&str])] = &[
    (
        (
            // Forwarded: `$f` was captured as a `path`, and rustc keeps that
            // when it is handed on — the `block` arm does not take it. Reading
            // a metavariable as "accepts anything" picked that arm, which
            // applies nothing, and reported the function the real arm calls as
            // dead.
            "a metavariable keeps its fragment when forwarded",
            r#"
macro_rules! choose {
    ($body:block) => { $body };
    ($f:path) => { $f(); };
}
macro_rules! wrapper {
    ($f:path) => { choose!($f); };
}
fn live_helper() {}
fn used() { wrapper!(live_helper); }
fn main() { used(); }
"#,
            &[],
        ),
        &["live_helper"],
    ),
    (
        (
            // The same one step subtler: substituting the metavariable by a
            // plain identifier let an `ident` arm take a forwarded `path`.
            // rustc keeps a matched fragment opaque — only a matcher of the
            // same kind consumes it.
            "a forwarded path is not an ident",
            r#"
macro_rules! choose {
    ($ignored:ident) => {};
    ($f:path) => { $f(); };
}
macro_rules! wrapper {
    ($f:path) => { choose!($f); };
}
fn live_helper() {}
fn used() { wrapper!(live_helper); }
fn main() { used(); }
"#,
            &[],
        ),
        &["live_helper"],
    ),
    (
        (
            // `expr_2021` and `expr` are one fragment under two names — rustc
            // takes the first arm and calls the function. Comparing the names
            // alone rejected it, picked the empty arm, and could report a live
            // function as dead.
            "an edition variant of the same fragment",
            r#"
macro_rules! choose {
    ($f:expr) => { $f(); };
    ($ignored:expr_2021) => {};
}
macro_rules! wrapper {
    ($f:expr_2021) => { choose!($f); };
}
fn live_helper() {}
fn used() { wrapper!(live_helper); }
fn main() { used(); }
"#,
            &[],
        ),
        &["live_helper"],
    ),
    (
        (
            // `const { … }` is an `expr` from edition 2024 and never an
            // `expr_2021`. Parsing both with the same parser let the first arm
            // take it, and that arm applies nothing.
            "an edition-2024 expression is not an expr_2021",
            r#"
macro_rules! choose {
    ($ignored:expr_2021, $also:path) => {};
    ($modern:expr, $f:path) => { $f(); };
}
fn live_helper() {}
fn used() { choose!(const { 1 }, live_helper); }
fn main() { used(); }
"#,
            &[],
        ),
        &["live_helper"],
    ),
    (
        (
            // `wrapper!` applies `$a` itself and hands `$b` to `end!`, which
            // applies it. The closure recognised `wrapper` in the first round —
            // before `end` was known — and never looked at it again, so the
            // forwarded position was lost.
            "a macro that both applies and forwards",
            r#"
macro_rules! end { ($f:path) => { $f(); }; }
macro_rules! wrapper { ($a:path, $b:path) => { $a(); end!($b); }; }
fn first() {}
fn second() {}
fn used() { wrapper!(first, second); }
fn main() { used(); }
"#,
            &[],
        ),
        &["first", "second"],
    ),
    (
        (
            // Two macros forwarding to each other, with rules of different
            // arity: `p!(w,x,y,z)` → `q!(x,y,w)` → `p!(y,x)` → `q!(x)` → `x()`.
            // Positions spread one hop per round, and the chain here is longer
            // than the number of macros — a round count bounded by that number
            // stopped early and reported `x` dead. The loop runs to a fixpoint.
            "a forwarding chain longer than the macro count",
            r#"
macro_rules! p {
    ($a:ident, $b:ident, $c:ident, $d:ident) => { q!($b, $c, $a) };
    ($a:ident, $b:ident) => { q!($b) };
}
macro_rules! q {
    ($a:ident, $b:ident, $c:ident) => { p!($b, $a) };
    ($a:ident) => { $a() };
}
fn w() {}
fn x() {}
fn y() {}
fn z() {}
fn used() { p!(w, x, y, z); }
fn main() { used(); }
"#,
            &[],
        ),
        &["x"],
    ),
    (
        (
            // `wrap!` hands `$f` on inside a group; the name is still the one
            // `end!` applies, found by looking into the group.
            "a metavariable forwarded inside a group",
            r#"
macro_rules! end { ($e:expr) => { ($e)(); }; }
macro_rules! wrap { ($f:path, $g:path) => { end!(($f)); }; }
fn first() {}
fn second() {}
fn used() { wrap!(first, second); }
fn main() { used(); }
"#,
            &["second"],
        ),
        &["first"],
    ),
];
