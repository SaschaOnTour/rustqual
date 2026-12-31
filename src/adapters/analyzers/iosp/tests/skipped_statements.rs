//! The statements the build may leave out, and the cap on how many places
//! a piece of logic is asked at.

use super::evaluated::{asked_in, assert_asked, Probe};

/// However many statements under a `cfg` and statement macros stand before
/// the first other one, they are asked as one, so the cap leaves room for
/// that statement (#89 R13-06), up to an item between them.
#[test]
fn statements_the_build_may_leave_out_are_asked_as_one() {
    let skipped = ["#[cfg(not(test))] let _y = b;"; 9].join(" ");
    let lines = [
        "fn f(b: bool) -> u8 {",
        &format!("    loop {{ {skipped} noop!(); h(); break; }}"),
        "    loop { noop!(); fn i() {} #[cfg(x)] h(); h(); break; }",
        "    0",
        "}",
    ];
    let probe = Probe(&lines);
    let at = |l, n| probe.at(l, n);
    let all = format!("{skipped} noop!();");
    let many = [
        probe.within(2, &all),
        at(2, "h()"),
        at(2, "noop"),
        at(2, "loop"),
    ];
    // An item between them ends the run: its code runs when it is called,
    // not here.
    let apart = [
        probe.within(3, "noop!();"),
        probe.within(3, "#[cfg(x)] h();"),
        at(3, "h(); break"),
        at(3, "noop"),
        at(3, "loop"),
    ];
    assert_asked(
        &probe.code(),
        &[("loop", 2, &[&many]), ("loop", 3, &[&apart])],
    );
}

/// A statement may be left out under a `cfg`, or a `cfg_attr` that gives one
/// at any depth (#89 R13-05); one that only sets a lint, at any depth, or
/// never applies leaves it in every build, so it is asked as any other
/// (R14-03). syn hangs a statement's attributes on the inner expression of
/// a cast, which still stands under them.
#[test]
fn only_an_attribute_that_gives_a_cfg_may_leave_a_statement_out() {
    let lines = [
        "fn f(b: bool) -> u8 {",
        "    loop { #[cfg_attr(test, cfg(any()))] let _y = b; h(); break; }",
        "    loop { #[cfg_attr(test, cfg_attr(x, cfg(any())))] let _y = b; h(); break; }",
        "    loop { #[cfg(x)] g() as u8; h(); break; }",
        "    loop { #[cfg_attr(test, allow(unused))] h(); break; }",
        "    loop { #[cfg_attr(test, cfg_attr(x, allow(unused)))] h(); break; }",
        "    loop { #[cfg_attr(false, cfg(any()))] h(); break; }",
        "    0",
        "}",
    ];
    let probe = Probe(&lines);
    let at = |l, n| probe.at(l, n);
    let left_out = |line, text| [probe.within(line, text), at(line, "h()"), at(line, "loop")];
    let given = left_out(2, "#[cfg_attr(test, cfg(any()))] let _y = b;");
    let nested = left_out(3, "#[cfg_attr(test, cfg_attr(x, cfg(any())))] let _y = b;");
    let cast = left_out(4, "#[cfg(x)] g() as u8;");
    let kept = |line| [at(line, "h()"), at(line, "loop")];
    let (lint, nested_lint, never) = (kept(5), kept(6), kept(7));
    assert_asked(
        &probe.code(),
        &[
            ("loop", 2, &[&given]),
            ("loop", 3, &[&nested]),
            ("loop", 4, &[&cast]),
            ("loop", 5, &[&lint]),
            ("loop", 6, &[&nested_lint]),
            ("loop", 7, &[&never]),
        ],
    );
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

/// An expression is asked where its code starts, after the attributes in
/// front of it, whichever node syn hangs them on: the expression itself, the
/// inner one of a cast, the left side of an assignment (#89 R14-03).
#[test]
fn an_expression_is_asked_after_its_attributes() {
    let lines = [
        "fn f(b: bool, mut y: u8) -> u8 {",
        "    if { #[allow(unused)] b } { return 1; }",
        "    loop { #[allow(unused)] g() as u8; break; }",
        "    loop { #[allow(unused)] y = g(b); break; }",
        "    y",
        "}",
    ];
    let probe = Probe(&lines);
    let at = |l, n| probe.at(l, n);
    assert_asked(
        &probe.code(),
        &[
            ("if", 2, &[&[at(2, "b }")]]),
            ("loop", 3, &[&[at(3, "g()"), at(3, "loop")]]),
            ("loop", 4, &[&[at(4, "y ="), at(4, "loop")]]),
        ],
    );
}
