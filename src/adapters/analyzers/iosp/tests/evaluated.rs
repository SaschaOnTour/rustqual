//! Where TQ-005 asks a coverage report whether each piece of logic ran: at
//! the code it waits for before it decides, the most telling place first.

use crate::adapters::analyzers::iosp::classify::{classify_function, Declared};
use crate::adapters::analyzers::iosp::types::Ask;
use crate::adapters::shared::project_scope::ProjectScope;
use crate::config::Config;

/// The places each piece of logic of `code`'s first fn is asked at, as
/// (kind, shown line, places), under `strict_error_propagation` so `?`
/// counts.
pub(super) fn asked_in(code: &str) -> Vec<(String, usize, Vec<Ask>)> {
    let syntax = syn::parse_file(code).unwrap();
    let scope = ProjectScope::from_files(&[("test.rs", &syntax)]);
    let mut config = Config::default();
    config.strict_error_propagation = true;
    let syn::Item::Fn(f) = &syntax.items[0] else {
        panic!("no fn")
    };
    let declared = Declared {
        name: "f",
        parent_type: None,
        sig: &f.sig,
        outer: &[],
    };
    let (_, metrics, _) = classify_function(&f.block, &config, &scope, declared);
    let logic = metrics.unwrap().logic_occurrences;
    logic
        .into_iter()
        .map(|l| (l.kind, l.line, l.asks))
        .collect()
}

/// A kind of logic, the line it is shown at, and the places each piece of
/// it there is asked at.
pub(super) type Expected<'a> = (&'a str, usize, &'a [&'a [Ask]]);

/// Asserts that each piece of logic of `kind` on `line` in `code` is asked
/// at the places given, in order.
#[track_caller]
pub(super) fn assert_asked(code: &str, expected: &[Expected]) {
    let found = asked_in(code);
    for (kind, line, places) in expected {
        let matching = found.iter().filter(|(k, l, _)| k == kind && l == line);
        let asks: Vec<&[Ask]> = matching.map(|(_, _, asks)| asks.as_slice()).collect();
        assert_eq!(asks, *places, "{kind} on line {line}");
    }
}

/// `llvm-cov` counts no keyword and counts a `?` in the region of its way
/// out, so a condition, a scrutinee, an iterator and the first statement of
/// a `loop` are asked where they start (an `if let` at its scrutinee); an
/// operator that needs both operands first at its right one, which runs
/// only once the left one has; a `loop` last at its keyword. The line shown
/// stays the keyword's. What only runs once the code before it has: the
/// last argument of a call (`x?.checked_add(1)?` is asked at the `1`, which
/// never runs when `x` is `None`), never a closure (it counts its calls); a
/// block at its first expression; `&&` at its left operand alone (the
/// right one may not run); a `loop` past an empty statement; a macro that
/// may leave early (any but the standard library's plain ones) where it
/// stands, then for a run inside it; where the awaited code may leave early
/// (a `?`, such a macro), every place is one where only a zero decides, and
/// a run inside a macro says only that it began.
#[test]
fn logic_is_asked_where_its_expression_runs() {
    let plain = "fn f(a: u8, s: &str) -> Option<u8> {\n    if let Some(x) = s.parse::<u8>().ok() { return Some(x); }\n    let _m = match a { 0 => 1, _ => 2 };\n    for _ in 0..a { let _b = a == 1; }\n    loop { let _ = a; break; }\n    let v: u8 = s\n        .parse().ok()?;\n    Some(a * v)\n}\n";
    let waiting = "fn f(x: Option<u8>, b: bool) -> Option<u8> {\n    let y = x?.checked_add(1)?;\n    if {b} { return None; }\n    let _ = x.filter(|_| b)?;\n    if b && y > 1 { return None; }\n    loop { ; break; }\n    if id!(b) { return None; }\n    Some(y)\n}\n";
    let unwrapped: &[Ask] = &[Ask::Begun((2, 27)), Ask::Begun((2, 12))];
    let cases: [(&str, &[Expected]); 2] = [
        (
            plain,
            &[
                ("if", 2, &[&[Ask::At((2, 21))]]),
                ("match", 3, &[&[Ask::At((3, 19))]]),
                ("for", 4, &[&[Ask::At((4, 13))]]),
                ("comparison", 4, &[&[Ask::At((4, 34)), Ask::At((4, 29))]]),
                ("loop", 5, &[&[Ask::At((5, 19)), Ask::At((5, 4))]]),
                ("?", 7, &[&[Ask::At((6, 16))]]),
                ("arithmetic", 8, &[&[Ask::At((8, 13)), Ask::At((8, 9))]]),
            ],
        ),
        (
            waiting,
            &[
                ("?", 2, &[unwrapped, &[Ask::At((2, 12))]]),
                ("if", 3, &[&[Ask::At((3, 8))]]),
                ("?", 4, &[&[Ask::At((4, 12))]]),
                ("if", 5, &[&[Ask::At((5, 7))]]),
                ("boolean_op", 5, &[&[Ask::At((5, 7))]]),
                ("loop", 6, &[&[Ask::At((6, 13)), Ask::At((6, 4))]]),
                (
                    "if",
                    7,
                    &[&[Ask::Begun((7, 7)), Ask::Entered((7, 7), (7, 13))]],
                ),
            ],
        ),
    ];
    for (code, expected) in cases {
        assert_asked(code, expected);
    }
}

/// A `loop` is asked at its first statement that runs: a function it
/// declares first runs when called, with a count of its own.
#[test]
fn a_loop_is_asked_at_its_first_statement_that_is_no_item() {
    let code = "fn f(a: u8) -> u8 {\n    loop {\n        fn helper() -> u8 { 1 }\n        let _ = a;\n        break helper();\n    }\n}\n";
    let found = asked_in(code);
    let asks = vec![Ask::At((4, 16)), Ask::At((2, 4))];
    assert_eq!(found, vec![("loop".to_string(), 2, asks)]);
}

/// What test-only code records is dropped with its places, so each piece of
/// production logic keeps its own.
#[test]
fn test_only_logic_takes_its_places_along() {
    let code = "fn f(a: u8) -> u8 {\n    #[cfg(test)]\n    let _ = a == 1;\n    if a > 2 { 1 } else { 0 }\n}\n";
    let found = asked_in(code);
    let asks = vec![Ask::At((4, 11)), Ask::At((4, 7))];
    let expected = [("if", asks.clone()), ("comparison", asks)];
    let found: Vec<_> = found
        .iter()
        .map(|(k, _, a)| (k.as_str(), a.clone()))
        .collect();
    assert_eq!(found, expected);
}

/// A `while` is asked at its condition, a `while let` at its scrutinee:
/// `llvm-cov` counts neither keyword nor the `let`.
#[test]
fn a_while_is_asked_at_its_condition() {
    let code = "fn f(mut v: Vec<u8>) {\n    while v.len() > 2 { v.pop(); }\n    while let Some(_) = v.pop() {}\n}\n";
    assert_asked(
        code,
        &[
            ("while", 2, &[&[Ask::At((2, 20)), Ask::At((2, 10))]]),
            ("while", 3, &[&[Ask::At((3, 24))]]),
        ],
    );
}

/// The place of `needle` on line `line` (1-based) of `lines`, 0-based.
fn place(lines: &[&str], line: usize, needle: &str) -> (usize, usize) {
    let column = lines[line - 1].find(needle).expect(needle);
    (line, lines[line - 1][..column].chars().count())
}

/// The lines of a probe, and its places by what stands there.
pub(super) struct Probe<'a>(pub(super) &'a [&'a str]);

impl Probe<'_> {
    pub(super) fn code(&self) -> String {
        self.0.join("\n")
    }
    pub(super) fn at(&self, line: usize, needle: &str) -> Ask {
        Ask::At(place(self.0, line, needle))
    }
    pub(super) fn begun(&self, line: usize, needle: &str) -> Ask {
        Ask::Begun(place(self.0, line, needle))
    }
    /// From where `text` starts on `line` to its end.
    pub(super) fn within(&self, line: usize, text: &str) -> Ask {
        let start = place(self.0, line, text);
        Ask::Within(start, (line, start.1 + text.chars().count()))
    }
    /// The same span, in code that may have left early.
    pub(super) fn entered(&self, line: usize, text: &str) -> Ask {
        let start = place(self.0, line, text);
        Ask::Entered(start, (line, start.1 + text.chars().count()))
    }
}

/// Each shape is asked where its code runs, never at a keyword, a label or
/// a parenthesis, which no region counts (the count there would be the code
/// before it): `||` at its left operand alone, a free call at its last
/// argument, parentheses and an `if`/`match` inside looked into, `unsafe`
/// and labelled blocks at their first statement, a statement macro for a
/// run inside, then the next statement, then where it stands, a `let`
/// without a value and an `async` block never.
#[test]
fn every_shape_is_asked_where_its_code_runs() {
    let lines = [
        "fn f(a: bool, b: bool, c: bool, x: u8) -> u8 {",
        "    if a || x > 1 { return 0; }",
        "    if check(a, b) { return 1; }",
        "    if (a || b) && c { return 2; }",
        "    let _ = x + if c { 1 } else { 2 };",
        "    let _ = match if c { x } else { 1 } { 0 => 1, _ => 2 };",
        "    loop { tick!(); break; }",
        "    loop { unsafe { g(); } break; }",
        "    loop { 'l: { g(); } break; }",
        "    loop { let z; break; }",
        "    loop { let _ = async { g() }; break; }",
        "    let _ = x * match c { true => 1, _ => 2 };",
        "    0",
        "}",
    ];
    let probe = Probe(&lines);
    let at = |line, needle| probe.at(line, needle);
    let statement_macro = [
        probe.within(7, "tick!();"),
        at(7, "break"),
        at(7, "tick"),
        at(7, "loop"),
    ];
    assert_asked(
        &probe.code(),
        &[
            ("if", 2, &[&[at(2, "a ||")]]),
            ("boolean_op", 2, &[&[at(2, "a ||")]]),
            ("if", 3, &[&[at(3, "b)"), at(3, "check")]]),
            ("if", 4, &[&[at(4, "a || b")]]),
            ("arithmetic", 5, &[&[at(5, "c {"), at(5, "x +")]]),
            ("match", 6, &[&[at(6, "c {")]]),
            ("loop", 7, &[&statement_macro]),
            ("loop", 8, &[&[at(8, "g()"), at(8, "loop")]]),
            ("loop", 9, &[&[at(9, "g()"), at(9, "loop")]]),
            ("loop", 10, &[&[at(10, "break"), at(10, "loop")]]),
            ("loop", 11, &[&[at(11, "break"), at(11, "loop")]]),
            ("arithmetic", 12, &[&[at(12, "c {"), at(12, "x *")]]),
        ],
    );
}

/// A `loop` ran once its body was entered, so its first statement is asked
/// where it begins, not at its last argument or right operand (#89 R12-02;
/// `it? + 1` with `it` always `None` entered the loop), looking into a
/// nested `loop`, `while` or `for`; a statement under a `cfg` only for a
/// run inside it, as the build may leave it out (R12-03), then the next
/// one; a tail macro without `;` is a statement macro too.
#[test]
fn a_loop_is_asked_where_its_body_begins() {
    let lines = [
        "fn f(it: Option<u8>, x: Option<u8>) -> Option<u8> {",
        "    loop { let y = it.next()?.wrapping_add(1); break; }",
        "    loop { #[cfg(test)] g(); h(); break; }",
        "    loop { let y = it? + 1; break; }",
        "    loop { loop { let _ = g(1, x?); break; } break; }",
        "    loop { while h(1, x?) { } break; }",
        "    loop { for _ in k(1, x?) { } break; }",
        "    if loop { let v = g(1, x?); break v; } { return None; }",
        "    loop { tick!() }",
        "    None",
        "}",
    ];
    let probe = Probe(&lines);
    let at = |l, n| probe.at(l, n);
    let cfg = probe.within(3, "#[cfg(test)] g();");
    let tail_macro = [probe.within(9, "tick!()"), at(9, "tick"), at(9, "loop")];
    let nested = [at(5, "g("), at(5, "loop { let")];
    assert_asked(
        &probe.code(),
        &[
            ("loop", 2, &[&[at(2, "it.next"), at(2, "loop")]]),
            ("loop", 3, &[&[cfg, at(3, "h()"), at(3, "loop")]]),
            ("loop", 4, &[&[at(4, "it?"), at(4, "loop")]]),
            ("loop", 5, &[&[at(5, "g("), at(5, "loop")], &nested]),
            ("loop", 6, &[&[at(6, "h("), at(6, "loop")]]),
            ("loop", 7, &[&[at(7, "k("), at(7, "loop")]]),
            ("if", 8, &[&[probe.begun(8, "g(")]]),
            ("loop", 9, &[&tail_macro]),
        ],
    );
}

/// A right operand or last argument that ends in a `?` may have left early,
/// so only a zero where it runs decides (`Begun`, #89 R12-05/06), and a run
/// inside a macro there is no run of the operator.
#[test]
fn an_operand_that_ends_in_a_question_mark_decides_by_a_zero_alone() {
    let lines = [
        "fn f(x: Option<u8>) -> Option<u8> {",
        "    let _ = 1 + x? * (x + const { 2 });",
        "    let _ = 1 + (x?);",
        "    let _ = Some(g(1, x?)?)?;",
        "    let _ = 1 + id!(x)?;",
        "    None",
        "}",
    ];
    let probe = Probe(&lines);
    let (at, begun) = (|l, n| probe.at(l, n), |l, n| probe.begun(l, n));
    let chain = [begun(2, "x + c"), begun(2, "x?"), begun(2, "1 +")];
    let outer = [begun(4, "x?"), begun(4, "g("), begun(4, "Some")];
    assert_asked(
        &probe.code(),
        &[
            (
                "arithmetic",
                2,
                &[
                    &chain,
                    &[begun(2, "x + c"), begun(2, "x?")],
                    &[at(2, "x + c")],
                ],
            ),
            ("arithmetic", 3, &[&[begun(3, "x?"), begun(3, "1 +")]]),
            (
                "?",
                4,
                &[&outer, &[begun(4, "x?"), begun(4, "g(")], &[at(4, "x?")]],
            ),
            (
                "arithmetic",
                5,
                &[&[begun(5, "id!"), probe.entered(5, "id!(x)"), begun(5, "1 +")]],
            ),
        ],
    );
}

/// Each piece of logic is asked at a few places at most: a long chain of
/// operators copied the places of every level into each (#89 R12-07).
#[test]
fn a_long_chain_asks_each_operator_at_a_few_places() {
    let chain = vec!["x"; 300].join(" + ");
    let code = format!("fn f(x: u8) -> u8 {{ {chain} }}");
    let found = asked_in(&code);
    assert_eq!(found.len(), 299);
    let most = found.iter().map(|(_, _, asks)| asks.len()).max();
    assert_eq!(most, Some(8));
    let macros = ["m!();"; 12].join(" ");
    let found = asked_in(&format!("fn f() {{ loop {{ {macros} break; }} }}"));
    assert_eq!(found[0].2.len(), 8, "{:?}", found[0].2);
}
