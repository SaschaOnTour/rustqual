use super::*;

/// Which names an invocation really calls, decided by the arm `macro_rules!`
/// itself would take: `(label, code, reported_dead, treated_as_called)`.
pub(super) type PositionCase = (&'static str, &'static str, &'static [&'static str]);

const CALLED_POSITION_CASES: &[(PositionCase, &[&str])] = &[
    (
        (
            "one rule applies argument 0",
            r#"
macro_rules! step {
    ($f:path, $label:path) => { $f(); };
}
fn live_helper() {}
fn dead_helper() {}
fn used() { step!(live_helper, dead_helper); }
fn main() { used(); }
"#,
            &["dead_helper"],
        ),
        &["live_helper"],
    ),
    (
        (
            // Two rules, mirrored. `macro_rules!` takes the first that matches,
            // so unioning the positions across rules said both arguments were
            // called and the second name lost its finding.
            "the first matching rule",
            r#"
macro_rules! choose {
    ($f:path, $value:expr) => { $f(); };
    ($value:expr, $f:path) => { $f(); };
}
fn live_helper() {}
fn dead_helper() {}
fn used() { choose!(live_helper, dead_helper); }
fn main() { used(); }
"#,
            &["dead_helper"],
        ),
        &["live_helper"],
    ),
    (
        (
            // The first arm matches and applies nothing; the later arm applies
            // its first parameter. Dropping the silent arms before selection
            // let that one answer for an invocation it never sees.
            "a silent first arm, a later applying one",
            r#"
macro_rules! choose {
    ($value:expr, $label:path) => { consume($value); };
    ($f:path, $value:expr) => { $f(); };
}
fn consume(_: u8) {}
fn live_helper() {}
fn dead_helper() {}
fn used() { choose!(live_helper, dead_helper); }
fn main() { used(); }
"#,
            &["live_helper", "dead_helper"],
        ),
        &[],
    ),
    (
        (
            // Same, with the later arm unreadable instead. That says nothing
            // about an invocation the first arm already matches; collapsing the
            // list on it fell back to "every argument is a call".
            "a silent first arm, a later unreadable one",
            r#"
macro_rules! choose {
    ($value:expr, $label:path) => { consume($value); };
    ($($f:path),*) => { $( $f(); )* };
}
fn consume(_: u8) {}
fn live_helper() {}
fn dead_helper() {}
fn used() { choose!(live_helper, dead_helper); }
fn main() { used(); }
"#,
            &["live_helper", "dead_helper"],
        ),
        &[],
    ),
    (
        (
            // `$body:block` does not accept a bare path, so rustc takes the
            // second arm and calls the function. Treating an unchecked fragment
            // as a match picked the first arm, registered no call, and reported
            // a live function as dead — the expensive direction.
            "a fragment that rejects the argument",
            r#"
macro_rules! choose {
    ($body:block) => { $body };
    ($f:path) => { $f(); };
}
fn live_helper() {}
fn used() { choose!(live_helper); }
fn main() { used(); }
"#,
            &[],
        ),
        &["live_helper"],
    ),
    (
        (
            // `vis` is the one fragment this cannot decide — it matches the
            // empty token stream too. Undecidable has to mean undecidable: the
            // walk stops and every argument counts.
            "a fragment that cannot be decided",
            r#"
macro_rules! choose {
    ($v:vis) => { };
    ($f:path) => { $f(); };
}
fn live_helper() {}
fn used() { choose!(live_helper); }
fn main() { used(); }
"#,
            &[],
        ),
        &["live_helper"],
    ),
    (
        (
            // `($f)()` is a call as much as `$f()` is; the scan only looked
            // for the argument group directly after the metavariable.
            "a parenthesised callee",
            r#"
macro_rules! invoke { ($f:path) => { ($f)(); }; }
fn live() {}
fn used() { invoke!(live); }
fn main() { used(); }
"#,
            &[],
        ),
        &["live"],
    ),
    (
        (
            // Two `go!` macros in two modules, applying different positions.
            // Which one an invocation reaches is textual scope rustqual does
            // not model; keying by name let the last definition answer for
            // both, and one really-called function was reported dead. Under a
            // name defined twice the shape is undecidable, and undecidable
            // means every argument is a possible callee.
            "a macro name defined twice",
            r#"
mod one {
    macro_rules! go { ($f:path, $g:path) => { $f(); }; }
    fn live_a() {}
    fn other_a() {}
    pub fn x() { go!(live_a, other_a); }
}
mod two {
    macro_rules! go { ($f:path, $g:path) => { $g(); }; }
    fn other_b() {}
    fn live_b() {}
    pub fn y() { go!(other_b, live_b); }
}
fn main() { one::x(); two::y(); }
"#,
            &[],
        ),
        &["live_a", "live_b"],
    ),
    (
        (
            // A name defined twice is undecidable only once one definition
            // calls through. Neither does here, so neither invocation vouches
            // for its argument — the `assert_eq!(x, dead)` shape, twice.
            "a macro name defined twice, neither calling through",
            r#"
mod one {
    macro_rules! go { ($f:path) => { let _ = stringify!($f); }; }
    fn dead_a() {}
    pub fn x() { go!(dead_a); }
}
mod two {
    macro_rules! go { ($f:path) => { let _ = 1; }; }
    fn dead_b() {}
    pub fn y() { go!(dead_b); }
}
fn main() { one::x(); two::y(); }
"#,
            &["dead_a", "dead_b"],
        ),
        &[],
    ),
    (
        (
            // The parenthesised callee is still text inside a quoting macro,
            // and `($f) { … }` is not a call at all.
            "a parenthesised metavariable that is not called",
            r#"
macro_rules! quoted { ($f:path) => { let _ = stringify!(($f)()); }; }
macro_rules! braced { ($f:path) => { let _ = ($f) {}; }; }
fn dead_quoted() {}
fn dead_braced() {}
fn used() { quoted!(dead_quoted); braced!(dead_braced); }
fn main() { used(); }
"#,
            &["dead_quoted", "dead_braced"],
        ),
        &[],
    ),
];

#[test]
fn only_the_called_argument_positions_count_as_calls() {
    let forwarded = super::forwarded_positions::FORWARDED_CASES;
    for ((label, code, dead), called) in CALLED_POSITION_CASES.iter().chain(forwarded) {
        let found = dead_code_warnings(&parse(code));
        let names: Vec<&str> = found.iter().map(|w| w.function_name()).collect();
        dead.iter()
            .for_each(|name| assert!(names.contains(name), "{label}: {name} {found:?}"));
        called
            .iter()
            .for_each(|name| assert!(!names.contains(name), "{label}: {name} {found:?}"));
    }
}
