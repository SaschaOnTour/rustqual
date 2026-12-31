//! Which places say only that code began: where it may leave early, and
//! where the build may leave statements out.

use super::evaluated::{asked_in, assert_asked, Probe};
use crate::adapters::analyzers::iosp::types::Ask;

/// A `cfg_attr` may give a statement a `cfg`, so it is passed over like one
/// (#89 R13-05); however many such statements and statement macros stand
/// before the first other one, they are asked as one, so the cap leaves
/// room for that statement (R13-06), up to an item between them.
#[test]
fn statements_the_build_may_leave_out_are_asked_as_one() {
    let skipped = ["#[cfg(not(test))] let _y = b;"; 9].join(" ");
    let lines = [
        "fn f(b: bool) -> u8 {",
        "    loop { #[cfg_attr(test, cfg(any()))] let _y = b; h(); break; }",
        &format!("    loop {{ {skipped} noop!(); h(); break; }}"),
        "    loop { noop!(); fn i() {} #[cfg(x)] h(); h(); break; }",
        "    0",
        "}",
    ];
    let probe = Probe(&lines);
    let at = |l, n| probe.at(l, n);
    let all = format!("{skipped} noop!();");
    let first = [
        probe.within(2, "#[cfg_attr(test, cfg(any()))] let _y = b;"),
        at(2, "h()"),
        at(2, "loop"),
    ];
    let many = [
        probe.within(3, &all),
        at(3, "h()"),
        at(3, "noop"),
        at(3, "loop"),
    ];
    // An item between them ends the run: its code runs when it is called,
    // not here.
    let apart = [
        probe.within(4, "noop!();"),
        probe.within(4, "#[cfg(x)] h();"),
        at(4, "h(); break"),
        at(4, "noop"),
        at(4, "loop"),
    ];
    assert_asked(
        &probe.code(),
        &[
            ("loop", 2, &[&first]),
            ("loop", 3, &[&many]),
            ("loop", 4, &[&apart]),
        ],
    );
}

/// Code that may leave early before it is done (`?`, `return`, `break`,
/// `continue`, a macro other than the standard library's plain ones, or
/// one whose tokens hold any of these) says only that it began where it
/// runs; what a closure, an `async` or `const` block or an item holds is
/// not run with it (#89 R13-01).
#[test]
fn only_code_that_may_leave_early_is_asked_whether_it_began() {
    let cases = [
        ("g(x?)", true),
        ("g({ return; })", true),
        ("loop { if g(0) { break; } }", true),
        ("loop { if g(0) { continue; } }", true),
        ("id!(x)", true),
        ("matches!(x?, 1)", true),
        ("matches!(x, 1)", false),
        ("matches!(id!(x), 1)", true),
        ("format!(\"{}\", id![x]).len()", true),
        ("matches!(x != Some(1), true)", false),
        ("g(x?, vec![0])", true),
        ("matches!(g(x?), 1)", true),
        ("vec![return][0]", true),
        ("vec![break][0]", true),
        ("vec![continue][0]", true),
        ("g(x)", false),
        ("g(h(|| { return 1; }))", false),
        ("g(h(async { return 1; }))", false),
        ("g(h(const { 1 }))", false),
        ("g({ fn i() { return; } 1 })", false),
    ];
    for (condition, exits) in cases {
        let code = format!("fn f(x: Option<u8>) -> Option<u8> {{\n    if {condition} == 1 {{ return None; }}\n    Some(0)\n}}\n");
        let found = asked_in(&code);
        let asks = found
            .iter()
            .find(|(kind, line, _)| kind == "if" && *line == 2);
        let asks = &asks.unwrap_or_else(|| panic!("{condition}: {found:?}")).2;
        let only_began = |ask: &Ask| matches!(ask, Ask::Begun(_) | Ask::Entered(..));
        let begun = asks.iter().all(only_began);
        let plain = !asks.iter().any(only_began);
        assert!(!asks.is_empty(), "{condition}");
        assert_eq!((begun, plain), (exits, !exits), "{condition}: {asks:?}");
    }
}

/// However many places the code holds, at most eight are asked: each is a
/// fallback for the one before.
#[test]
fn at_most_eight_places_are_asked() {
    let macros = "print!(); ".repeat(12);
    let code = format!("fn f() {{\n    if {{ {macros}g() }} {{}}\n}}\n");
    let found = asked_in(&code);
    let asks = found.iter().find(|(kind, _, _)| kind == "if");
    assert_eq!(asks.map(|(_, _, asks)| asks.len()), Some(8), "{found:?}");
}
