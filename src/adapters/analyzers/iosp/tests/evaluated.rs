//! Where TQ-005 asks a coverage report whether each piece of logic ran: at
//! the code it waits for before it decides, the most telling place first.

use crate::adapters::analyzers::iosp::classify::{classify_function, Declared};
use crate::adapters::analyzers::iosp::types::Ask;
use crate::adapters::shared::project_scope::ProjectScope;
use crate::config::Config;

/// The places each piece of logic of `code`'s first fn is asked at, as
/// (kind, shown line, places), under `strict_error_propagation` so `?`
/// counts.
fn asked_in(code: &str) -> Vec<(String, usize, Vec<Ask>)> {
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

/// Asserts that each piece of logic of `kind` on `line` in `code` is asked
/// at the places given, in order.
#[track_caller]
fn assert_asked(code: &str, expected: &[(&str, usize, &[&[Ask]])]) {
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
/// stays the keyword's.
#[test]
fn logic_is_asked_where_its_expression_runs() {
    let code = "fn f(a: u8, s: &str) -> Option<u8> {\n    if let Some(x) = s.parse::<u8>().ok() { return Some(x); }\n    let _m = match a { 0 => 1, _ => 2 };\n    for _ in 0..a { let _b = a == 1; }\n    loop { let _ = a; break; }\n    let v: u8 = s\n        .parse().ok()?;\n    Some(a * v)\n}\n";
    assert_asked(
        code,
        &[
            ("if", 2, &[&[Ask::At((2, 21))]]),
            ("match", 3, &[&[Ask::At((3, 19))]]),
            ("for", 4, &[&[Ask::At((4, 13))]]),
            ("comparison", 4, &[&[Ask::At((4, 34)), Ask::At((4, 29))]]),
            ("loop", 5, &[&[Ask::At((5, 19)), Ask::At((5, 4))]]),
            ("?", 7, &[&[Ask::At((6, 16))]]),
            ("arithmetic", 8, &[&[Ask::At((8, 13)), Ask::At((8, 9))]]),
        ],
    );
}

/// What only runs once the code before it has: the last argument of a call
/// (`x?.checked_add(1)?` is asked at the `1`, which never runs when `x` is
/// `None`), never a closure (it counts its calls); a block at its first
/// expression; `&&` at its left operand alone (the right one may not run);
/// a `loop` past an empty statement; a macro where it stands, then for a
/// run inside it.
#[test]
fn logic_is_asked_at_the_code_it_waits_for() {
    let code = "fn f(x: Option<u8>, b: bool) -> Option<u8> {\n    let y = x?.checked_add(1)?;\n    if {b} { return None; }\n    let _ = x.filter(|_| b)?;\n    if b && y > 1 { return None; }\n    loop { ; break; }\n    if id!(b) { return None; }\n    Some(y)\n}\n";
    let unwrapped: &[Ask] = &[Ask::At((2, 27)), Ask::At((2, 12))];
    let call: &[Ask] = &[Ask::At((7, 7)), Ask::Within((7, 7), (7, 13))];
    assert_asked(
        code,
        &[
            ("?", 2, &[unwrapped, &[Ask::At((2, 12))]]),
            ("if", 3, &[&[Ask::At((3, 8))]]),
            ("?", 4, &[&[Ask::At((4, 12))]]),
            ("if", 5, &[&[Ask::At((5, 7))]]),
            ("boolean_op", 5, &[&[Ask::At((5, 7))]]),
            ("loop", 6, &[&[Ask::At((6, 13)), Ask::At((6, 4))]]),
            ("if", 7, &[call]),
        ],
    );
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

/// Each shape is asked where its code runs, never at a keyword, a label or
/// a parenthesis, which no region counts (the count there would be the code
/// before it): `||` at its left operand alone, a free call at its last
/// argument, parentheses and an `if`/`match` inside looked into, `unsafe`
/// and labelled blocks at their first statement, a statement macro where it
/// stands and then for a run inside, an `async` block never.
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
    let code = lines.join("\n");
    let at = |line, needle| Ask::At(place(&lines, line, needle));
    let tick = place(&lines, 7, "tick");
    let tick_end = (7, tick.1 + "tick!();".chars().count());
    let statement_macro = [at(7, "tick"), Ask::Within(tick, tick_end), at(7, "loop")];
    assert_asked(
        &code,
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
            ("loop", 10, &[&[at(10, "let z"), at(10, "loop")]]),
            ("loop", 11, &[&[at(11, "loop")]]),
            ("arithmetic", 12, &[&[at(12, "c {"), at(12, "x *")]]),
        ],
    );
}
