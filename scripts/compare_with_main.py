#!/usr/bin/env python3
r"""Run two rustqual binaries over a corpus of small projects and show every
output that differs.

Tests pin the cases someone wrote down; a change at a shared place (how a
function is named, how a group is keyed) reaches every case nobody did. This
script is the check for those: build the base (usually `origin/main`) and the
branch, run both over the corpus in every format, and explain each difference
before handing the change over. A difference that is a fix becomes a test.

    git worktree add --detach /tmp/rq-main origin/main
    cargo build --manifest-path /tmp/rq-main/Cargo.toml
    cargo build
    python3 -I scripts/compare_with_main.py \
        /tmp/rq-main/target/debug/rustqual target/debug/rustqual

Options: `--cases a,b` runs only those cases, `--check` also runs
`cargo check` on each project (it must compile), `--keep` leaves the projects
in place, `--drop REGEX` (repeatable) removes what matches from both outputs,
for a difference already explained, and `--drop-key KEY` (repeatable) every
JSON member of that name (`--drop-key column` for a column added). Version
numbers are always left out, and JSON is compared one value per line. With `RIDX` naming the `ridx` binary, cases whose name starts with
`index` are analysed with a fresh SCIP index. Exit code 1 if anything differs.
"""

import argparse
import difflib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

PLAIN = "[test_quality]\nenabled = false\n"
GROUPS = PLAIN + "[duplicates]\nmin_lines = 1\nmin_tokens = 1\nmin_statements = 3\n"
NO_DUPLICATES = PLAIN + "[duplicates]\nmin_lines = 100\nmin_tokens = 1\nmin_statements = 3\n"
ONE_PARAM = NO_DUPLICATES + "[srp]\nmax_parameters = 1\n"
WITH_TESTS = ""

MODES = {
    "findings": ["--findings"],
    "verbose": ["--verbose"],
    "json": ["--format", "json"],
    "html": ["--format", "html"],
    "ai": ["--format", "ai"],
    "ai-json": ["--format", "ai-json"],
    "text": ["--format", "text"],
    "github": ["--format", "github"],
    "sarif": ["--format", "sarif"],
    "dot": ["--format", "dot"],
}

ENUM = "pub enum E { A, B, C }\n"
MATCH_ONE = "match e { E::A => 1, E::B => 0, E::C => 2 }"
MATCH_TWO = "match e { E::A => x + 5, E::B => x * x, E::C => x - 2 }"
RUN_A = "let a = x + 1; let b = a * 2; let c = b - 1; let d = c / 2;"
RUN_B = "let p = x * x; let q = p + 4; let r = q % 13; let s = r * p; let t = s / 3;"
STRUCT_S = "pub struct S { a: u8, b: u8, c: u8 }\n"


def three(body):
    return "".join(f"pub fn {f}(e: &E, x: i32) -> i32 {{ {body} }}\n" for f in "abc")


def pair(left, right):
    return f"pub fn left(x: i32) -> i32 {{ {left} }}\npub fn right(x: i32) -> i32 {{ {right} }}\n"


def corpus():
    """Every case: name -> (src/lib.rs, rustqual.toml). A `_ctrl` case changes
    one property of the case before it (mostly a line break)."""
    c = {}

    def add(name, src, conf=NO_DUPLICATES):
        c[name] = (src, conf)

    def ctrl(name, old, new, conf=None):
        src, base_conf = c[name]
        add(name + "_ctrl", src.replace(old, new, 1), conf or base_conf)

    # Repeated matches: two per function, in traits, in inline modules.
    add("two_match", ENUM + three(f"let a = {MATCH_ONE}; let b = {MATCH_TWO}; a + b"))
    ctrl("two_match", "; let b", ";\nlet b")
    add("trait_match", ENUM + "pub trait T {\n" + three(MATCH_ONE).replace("pub fn", "fn") + "}\n")
    add("trait_impl", ENUM + "pub struct W;\nimpl W {\n" + three(MATCH_ONE) + "}\n")
    add("nested_trait", ENUM + "pub fn outer() { trait T {\n" + three(MATCH_ONE).replace("pub fn", "fn") + "} }\n")
    add(
        "module_match",
        ENUM + "".join(f"pub mod {m} {{ use super::E; pub fn go(e: &E) -> i32 {{ {MATCH_ONE} }} }} " for m in "abc") + "\n",
    )
    add("module_split", c["module_match"][0].replace("} } ", "} }\n"))
    add("const_scope", ENUM + f"pub fn outer() {{ const M: u8 = {{ let e = E::A; {MATCH_ONE} }}; }}\n" + three(MATCH_ONE))
    add(
        "two_match_groups",
        ENUM
        + "".join(
            f"pub fn {f}(e: &E, x: i32) -> i32 {{ {MATCH_ONE} }} pub fn {g}(e: &E, x: i32) -> i32 {{ {MATCH_TWO} }}\n"
            for f, g in zip("abc", "def")
        ),
    )

    # Fragments and duplicates sharing lines.
    add("two_frag", pair(RUN_A + " assert!(d > 1); " + RUN_B + " t + x", RUN_A + " if d == 1 { return 7; } " + RUN_B + " t - x"))
    ctrl("two_frag", " let p", "\nlet p")
    add("multi_frag", pair(RUN_A + " assert!(d > 1); " + RUN_A + " d + x", RUN_A + " d - x"))
    ctrl("multi_frag", "; let a", ";\nlet a")
    two_groups = (
        f"pub fn a(x: i32) -> i32 {{ {RUN_A} d + x }} pub fn c(x: i32) -> i32 {{ {RUN_B} t + x }}\n"
        f"pub fn b(x: i32) -> i32 {{ {RUN_A} d + x }} pub fn d(x: i32) -> i32 {{ {RUN_B} t + x }}\n"
    )
    add("two_groups", two_groups, GROUPS)
    swapped = two_groups.replace("pub fn b", "pub fn tmp").replace("pub fn d", "pub fn b").replace("pub fn tmp", "pub fn d")
    add("ids_groups", swapped, GROUPS)
    add(
        "twin_dupe",
        f"pub mod a {{ pub fn f(x: i32) -> i32 {{ {RUN_A} d + x }} }} pub mod b {{ pub fn f(x: i32) -> i32 {{ {RUN_A} d + x }} }}\n",
        GROUPS,
    )

    # Wildcard imports.
    add("wild", "pub fn run() -> u8 { use std::cmp::*; max(1, 2) }\n")
    ctrl("wild", "{ use", "{\nuse")
    add("wild_mod", "use std::cmp::*; pub fn run() -> u8 { max(1, 2) }\n")
    add("deh", "pub fn run(x: &dyn std::any::Any) -> bool { x.downcast_ref::<u8>().is_some() }\n")

    # Boilerplate.
    add("bp_nested", STRUCT_S + "pub fn outer() { fn inner() -> S { S { a: 1, b: 2, c: 3 } } let x = S { a: 4, b: 5, c: 6 }; inner(); }\n")
    add("bp_direct", STRUCT_S + "pub fn outer() { let y = S { a: 1, b: 2, c: 3 }; let x = S { a: 4, b: 5, c: 6 }; }\n")
    add(
        "bp_solo",
        STRUCT_S
        + "// qual:api\npub fn outer() -> (u8, u8, u8) { fn inner() -> S { S { a: 1, b: 2, c: 1 } } "
        "let x = S { a: 2, b: 1, c: 2 }; let y = inner(); (x.a, x.b, y.c) }\n",
    )
    add(
        "bp_solo_ctrl",
        STRUCT_S
        + "fn inner() -> S { S { a: 1, b: 2, c: 1 } }\n// qual:api\npub fn outer() -> (u8, u8, u8) { "
        "let x = S { a: 2, b: 1, c: 2 }; let y = inner(); (x.a, x.b, y.c) }\n",
    )
    add(
        "getter",
        "pub struct S { a: u8, b: u8 }\nimpl S { pub fn get_a(&self) -> u8 { self.a } "
        "pub fn get_b(&self) -> u8 { self.b } pub fn set_a(&mut self, v: u8) { self.a = v; } }\n",
    )

    # Two functions of one name on one line.
    add("twin_param", "pub mod a { pub fn f(x: u8, y: u8) {} } pub mod b { pub fn f(x: u8, y: u8) {} }\n", ONE_PARAM)
    add(
        "twin_tq",
        "pub struct A; pub trait T { fn f(&self); } pub trait U { fn f(&self); }\n"
        "impl T for A { fn f(&self) {} } impl U for A { fn f(&self) {} }\n#[test] fn z() { assert!(true); }\n",
        WITH_TESTS,
    )
    add("twin_struct", "pub struct G<T>(T);\nimpl G<u8> { pub fn f(&self) {} } impl G<u16> { pub fn f(&self) {} }\n")
    add("twin_dead", "pub mod a { pub fn f() {} } pub mod b { pub fn f() {} }\n")
    add(
        "twin_long",
        "pub mod a { pub fn f() {} } pub mod b { pub fn f() {\n let x = 2;\n let z = x;\n} }\n",
        NO_DUPLICATES + "[complexity]\nmax_function_lines = 2\n",
    )
    add(
        "twin_io",
        "pub mod a { pub fn f(x: u8) -> u8 { if x > 1 { super::g(x - 1) } else { 0 } } } "
        "pub mod b { pub fn f(x: u8) -> u8 { if x > 1 { super::h(x - 1) } else { 0 } } }\n"
        "fn g(x: u8) -> u8 { if x > 1 { h(x - 1) } else { x } }\nfn h(x: u8) -> u8 { if x > 1 { g(x - 1) } else { x } }\n",
    )
    twin_same = (
        "pub trait T { fn f(x: u8); } pub trait U { fn f(x: u8); } pub struct A;\n"
        "impl T for A { fn f(x: u8) { if x > 1 { g(x); } } } impl U for A { fn f(x: u8) { if x > 2 { h(x); } } }\n"
        "fn g(x: u8) -> u8 { if x > 1 { h(x - 1) } else { x } }\nfn h(x: u8) -> u8 { if x > 2 { g(x - 1) } else { x } }\n"
    )
    no_dry = "[duplicates]\nenabled = false\n" + PLAIN
    add("twin_same", twin_same, no_dry)
    add("complex_same", twin_same.replace("if x > 2 { h(x); }", "if x > 2 { if x > 3 { h(x); } }"), no_dry + "[complexity]\nmax_cognitive = 2\n")
    add("unicode", "/*é🦀*/\tpub fn größe() {} pub fn r#type() {}\r\npub fn\n  other() {}\n")
    add("nonpath", "pub struct A; pub trait T { fn f(&self); } impl T for &A { fn f(&self) {} } impl T for A { fn f(&self) {} }\n")
    add(
        "nonpath_param",
        "pub struct A; pub trait T { fn f(&self, x: u8, y: u8); } impl T for &A { fn f(&self, x: u8, y: u8) {} } "
        "impl T for A { fn f(&self, x: u8, y: u8) {} }\n",
        ONE_PARAM,
    )

    # Types a method's name is spelled with.
    tests = "\n#[test] fn x() { assert!(true); }\n"
    add("paren", "pub struct A; impl (A) { pub fn q(&self) -> u8 { 1 } } pub fn q() -> u8 { 2 }\n// qual:api\npub fn run() -> u8 { A.q() + q() }" + tests, WITH_TESTS)
    ctrl("paren", "(A)", "A")
    add(
        "tq_paren",
        "pub struct G<T>(T); impl<T> (G<T>) { pub fn q(&self) -> u8 { 1 } } pub fn q() -> u8 { 2 }\n"
        "// qual:api\npub fn run() -> u8 { G(1u8).q() + q() }" + tests,
        WITH_TESTS,
    )
    add(
        "tq_dyn",
        "pub trait T {} impl dyn T { pub fn q(&self) -> u8 { 1 } } pub fn q() -> u8 { 2 }\n"
        "// qual:api\npub fn run(t: &(dyn T + 'static)) -> u8 { t.q() + q() }" + tests,
        WITH_TESTS,
    )
    add(
        "tq_method",
        "pub struct G<T>(T); impl G<u8> { pub fn q(&self) -> u8 { 1 } } impl G<u16> { pub fn q(&self) -> u8 { 2 } }\n"
        "// qual:api\npub fn run() -> u8 { G(1u8).q() + G(2u16).q() }" + tests,
        WITH_TESTS,
    )
    add(
        "tq_twins",
        "pub mod a { pub fn q() -> u8 { 1 } } pub mod b { pub fn q() -> u8 { 2 } }\n// qual:api\npub fn run() -> u8 { a::q() + b::q() }" + tests,
        WITH_TESTS,
    )
    add(
        "q_inline",
        "pub mod m { pub struct A; impl A { pub fn q(&self) -> u8 { 2 } } } pub struct A; impl A { pub fn q(&self) -> u8 { 1 } }\n"
        "// qual:api\npub fn run() -> u8 { m::A.q() + A.q() }" + tests,
        WITH_TESTS,
    )
    add("tq_same_line", "#[cfg(test)] mod a { #[test] fn q() {} } #[cfg(test)] mod b { #[test] fn q() {} }\n", WITH_TESTS)
    add(
        "free_shadow",
        "pub struct B; impl B { pub fn q(&self) -> u8 { 1 } } pub fn q() -> u8 { 2 }\n"
        "// qual:api\npub fn run() -> u8 { B.q() + q() }\n#[test] fn x() { assert_eq!(q(), 2); }\n",
        WITH_TESTS,
    )
    add(
        "raw",
        "pub struct B; impl B { pub fn r#type(&self) -> u8 { 1 } } pub fn r#type() -> u8 { 2 }\n"
        "// qual:api\npub fn run() -> u8 { B.r#type() + r#type() }" + tests,
        WITH_TESTS,
    )

    # A SCIP index telling two declarations on one line apart.
    add("index", "pub struct A; pub struct B;\nimpl A { pub fn f() -> u8 { 1 } } impl B { pub fn f() -> u8 { 2 } }\n// qual:api\npub fn run() -> u8 { A::f() }\n")
    ctrl("index", "} impl B", "}\nimpl B")
    add("index_inline", "pub mod a { pub fn f() -> u8 { 1 } } pub mod b { pub fn f() -> u8 { 2 } }\n// qual:api\npub fn run() -> u8 { a::f() }\n")
    ctrl("index_inline", "} } pub mod b", "} }\npub mod b")
    add("index_tq", c["index_inline"][0] + "pub fn unrelated() -> u8 { 1 }\n#[test] fn x() { assert_eq!(unrelated(), 1); }\n", WITH_TESTS)
    ctrl("index_tq", "} } pub mod b", "} }\npub mod b")

    # Markers on a line shared with the next item.
    allow_params = '// qual:allow(srp, max_parameters=2) reason: "for a"\n'
    srp_only = ONE_PARAM.replace("min_lines = 100", "enabled = false\nmin_lines = 100")
    add("allow_clean", allow_params + "pub fn a(x: u8, y: u8) {} pub fn b(x: u8, y: u8) {}\n", srp_only)
    ctrl("allow_clean", "} pub fn b", "}\n\n\n\n\n\npub fn b")
    add("allow_boundary", allow_params + "pub fn a(x: u8, y: u8) {\n} pub fn b(x: u8, y: u8) {}\n", srp_only)
    ctrl("allow_boundary", "} pub fn b", "}\npub fn b")
    add("api", "// qual:api\npub fn a() {} pub fn b() {}\n")
    ctrl("api", "} pub fn b", "}\npub fn b")
    add("api_boundary", "// qual:api\npub fn a() {\n} pub fn b() {}\n")
    add(
        "allow_body",
        '// qual:allow(complexity, max_function_lines=4) reason: "for a"\npub fn a() {} pub fn b() {\n let x = 1;\n let _ = x;\n}\n',
        no_dry + "[complexity]\nmax_function_lines = 2\n",
    )
    ctrl("allow_body", "} pub fn b", "}\npub fn b")

    # Functions inside functions.
    add("inner_math", "// qual:api\npub fn outer() {\n fn inner(x: u8) -> u8 { x + 42 }\n let _ = inner(1);\n}\n")
    add("inner_math_ctrl", "// qual:api\npub fn outer() {\n let _ = inner(1);\n}\nfn inner(x: u8) -> u8 { x + 42 }\n")
    add("inner_in_method", "pub struct S;\nimpl S { pub fn outer(&self) {\n fn inner(x: u8) -> u8 { x + 42 }\n let _ = inner(1);\n} }\n")
    add("nested_method", "pub fn outer() {\nstruct H; impl H { fn inner(&self) -> u8 { 1 } }\n}\n")
    add("nested_params", "// qual:api\npub fn outer() { fn inner(x: u8, y: u8) {} inner(1, 2); }\n", ONE_PARAM)
    add("nested_params_ctrl", "fn inner(x: u8, y: u8) {}\n// qual:api\npub fn outer() { inner(1, 2); }\n", ONE_PARAM)
    add("nested_both", "pub fn outer() { fn a() {} fn b() {} a(); b(); }\n")
    add("nested_magic", "// qual:api\npub fn outer() {\n fn inner() -> u8 { 42 }\n let _ = inner();\n}\n")
    add("nested_magic_ctrl", "// qual:api\npub fn outer() {\n let _ = inner();\n}\nfn inner() -> u8 { 42 }\n")
    add(
        "nested_tq",
        "// qual:api\npub fn outer() { struct H; impl H { fn inner(&self) -> u8 { 1 } } let _ = H.inner(); }" + tests,
        WITH_TESTS,
    )
    add("nested_tq_ctrl", "struct H; impl H { fn inner(&self) -> u8 { 1 } }\n// qual:api\npub fn outer() { let _ = H.inner(); }" + tests, WITH_TESTS)
    lets = "\n let a = 1;\n let b = a;\n let c = b;\n let _ = c;"
    add(
        "nested_marker_deep",
        '// qual:api\n// qual:allow(complexity, magic_numbers) reason: "a table"\n'
        "pub fn outer() -> u32 {" + lets + "\n fn table(y: u32) -> u32 { y * 4096 + 65535 }\n table(1)\n}\n",
    )
    add(
        "nested_srp",
        "// qual:api\npub fn entry(x: u32) -> u32 { let a = top(x); let b = top(a); b }\n"
        "fn top(x: u32) -> u32 { fn inner(y: u32) -> u32 { let z = helper(y); z } let r = inner(x); r }\n"
        "fn helper(y: u32) -> u32 { let k = y; k }\n",
        NO_DUPLICATES + "[srp]\nmax_independent_clusters = 1\nmin_cluster_statements = 2\n",
    )

    # A type in front of a path (`<W<u8>>::make`) may name a method.
    add(
        "qself_call",
        "pub struct W<T>(pub T);\nimpl<T: Copy> W<T> { pub fn make(t: T) -> Self { W(t) } pub fn get(&self) -> T { self.0 } }\n"
        "// qual:api\npub fn entry() -> u8 { W::make(1u8).get() }\n"
        "#[test] fn t() { let w = <W<u8>>::make(3); assert_eq!(<W<u8>>::get(&w), 3); }\n",
        WITH_TESTS,
    )

    # Round two of the review: what a marker, an import and a local function
    # reach, columns where names share a line, call kinds through aliases.
    add("glob_two", '// qual:allow(dry, wildcard_imports) reason: "one"\nuse std::cmp::*; use std::collections::*;\n'
        "// qual:api\npub fn run() -> VecDeque<u8> { VecDeque::from([max(1, 2)]) }\n", PLAIN)
    add("glob_line", '// qual:allow(dry, wildcard_imports) reason: "first"\n// qual:api\npub fn a() {} use std::cmp::*;\n'
        "// qual:api\npub fn run() -> u8 { max(1, 2) }\n", PLAIN)
    add("glob_in_fn", "// qual:api\npub fn run() -> u8 {\n    use std::cmp::*;\n    max(1, 2)\n}\n", PLAIN)
    add("glob_local_mod", "// qual:api\npub fn outer() { mod local { use std::cmp::*; pub fn m() -> u8 { max(1, 2) } } }\n", PLAIN)
    add("match_beside", ENUM + '// qual:allow(dry, repeated_matches) reason: "first"\n'
        + "pub fn g() {} " + three(MATCH_ONE), GROUPS)
    add("column_one", "pub fn\nf(x: u8, y: u8) {}\n", ONE_PARAM)
    add("namesakes_one_line", "pub mod m { pub struct A; impl A { pub fn f(x: u8, y: u8) {} } } "
        "pub mod n { pub struct A; impl A { pub fn f(x: u8, y: u8) {} } }\n", ONE_PARAM)
    b_and_q = ("pub struct B(pub u8);\nimpl B { pub fn q(&self) -> u8 { self.0 } }\npub fn q() -> u8 { 1 }\n"
               "// qual:api\npub fn run() -> u8 { B(1).q() + q() }\n")
    add("alias_kind", b_and_q + "#[cfg(test)] mod tests { use super::q as free; #[test] fn check() { assert_eq!(free(), 1); } }\n",
        WITH_TESTS)
    add("associated_kind", "pub struct B(pub u8);\nimpl B { pub fn q(&self) -> u8 { self.0 } }\n"
        "pub struct C; impl C { pub fn q() -> u8 { 1 } }\n// qual:api\npub fn run() -> u8 { B(1).q() + C::q() }\n"
        "#[test] fn check() { assert_eq!(B(1).q(), 1); }\n", WITH_TESTS)
    add("local_in_method", "pub struct B(pub u8);\nimpl B {\n    // qual:api\n    "
        "pub fn run(&self) -> u8 { fn leaf() -> u8 { 1 } self.0 + leaf() }\n}\n"
        "// qual:api\npub fn other() -> u8 { 1 }\n#[test] fn unrelated() { assert_eq!(other(), 1); }\n", WITH_TESTS)
    add("local_uncalled", b_and_q + "// qual:api\npub fn via() -> u8 { fn unused() { B(1).q(); } q() }\n"
        "#[test] fn t() { assert_eq!(via(), 1); }\n", WITH_TESTS)
    add("test_local_assert", "// qual:api\npub fn run() -> u8 { 1 }\n#[test] fn t() { fn hidden() { assert_eq!(run(), 1); } }\n",
        WITH_TESTS)
    add("marker_outer_second", '// qual:allow(complexity, magic_numbers) reason: "local"\n'
        "pub fn outer(x: i32) -> i32 { fn a(x: i32) -> i32 { x + 42 } fn b(x: i32) -> i32 { x * 4096 } a(x) + b(x) }\n")
    add("test_only_const", "pub fn run() { #[cfg(test)] const C: () = { fn h() -> u8 { Some(1).unwrap() } }; }\n")

    # Round three: own calls through paths, recursion rings, local functions
    # of one name in two bodies, a test's own helper, `cfg` variants.
    add("path_own_calls", "pub mod m { pub struct A; impl A { pub fn g(x: u8) -> u8 { if x > 0 { x } else { 1 } } } }\n"
        "pub fn new() -> u8 { 1 }\n"
        "// qual:api\npub fn run(x: u8) -> u8 { if x > 0 { crate::m::A::g(x) + String::new().len() as u8 } else { new() } }\n", PLAIN)
    add("recursive_ring", "// qual:recursive\npub fn a(x: u8) -> u8 { if x > 1 { b(x - 1) } else { x } }\n"
        "// qual:recursive\npub fn b(x: u8) -> u8 { if x > 1 { a(x - 1) } else { x } }\n", PLAIN)
    add("local_namesakes", "fn run(x: u8) -> u8 { fn leaf(x: u8) -> u8 { if x > 1 { x } else { 0 } } leaf(x) }\n"
        "fn other(x: u8) -> u8 { fn leaf(x: u8) -> u8 { if x > 2 { x } else { 1 } } leaf(x) }\n"
        "fn main() { let _ = run(1) + other(2); }\n#[test] fn unit() { assert_eq!(other(1), 1); }\n", WITH_TESTS)
    add("test_own_helper", "// qual:api\npub fn work() -> u8 { 1 }\n"
        "#[test] fn unit() { fn check(x: u8) { assert_eq!(x, 1); } check(1); }\n", WITH_TESTS)
    add("cfg_variants", '// qual:api\npub fn run() -> u8 {\n    #[cfg(feature = "a")]\n    fn imp() -> u8 { 1 }\n'
        '    #[cfg(not(feature = "a"))]\n    fn imp() -> u8 { 2 }\n    imp()\n}\n', WITH_TESTS)
    add("foreign_module_import", "pub mod io { pub fn flush() {} }\n#[derive(Debug)] pub struct Error;\n"
        "pub mod util { use std::io;\n// qual:api\npub fn check(ok: bool) -> Result<(), io::Error> {\n"
        'if ok { Ok(()) } else { Err(io::Error::new(io::ErrorKind::Other, "bad")) } } }\n', PLAIN)
    add("foreign_impl_owner", "pub trait Ext { fn e(&self) -> u8; }\nimpl Ext for Vec<u8> { fn e(&self) -> u8 { 1 } }\n"
        "// qual:api\npub fn f(x: u8) -> Vec<u8> { if x > 0 { Vec::with_capacity(4) } else { Vec::new() } }\n", PLAIN)
    add("module_in_body", "// qual:api\npub fn run(x: u8) -> u8 {\n    fn leaf(x: u8) -> u8 { x }\n"
        "    mod m { pub fn leaf(x: u8) -> u8 { x + 1 }\n    pub fn y(x: u8) -> u8 { if x > 1 { leaf(x) } else { 0 } } }\n"
        "    leaf(x) + m::y(x)\n}\n", PLAIN)
    add("dispatch_match", "pub enum E { A, B }\nfn on_a() -> u8 { 1 }\nfn on_b() -> u8 { 2 }\n"
        "// qual:api\npub fn run(e: E) -> u8 { match e { E::A => on_a(), E::B => on_b() } }\n", PLAIN)
    return c


def run(cwd, *args):
    env = dict(os.environ, RUSTC_WRAPPER="", RAYON_NUM_THREADS="2")
    return subprocess.run(args, cwd=cwd, text=True, capture_output=True, timeout=300, env=env)


def write_project(path, src, conf):
    (path / "src").mkdir(parents=True, exist_ok=True)
    (path / "src/lib.rs").write_text(src)
    (path / "Cargo.toml").write_text('[package]\nname = "sample"\nversion = "0.1.0"\nedition = "2024"\n')
    (path / "rustqual.toml").write_text(conf)


LIMIT = int(os.environ.get("DIFF_LINES", "40"))
VERSION = re.compile(r"((?:version|rustqual)[\"':\s]*v?)\d+\.\d+\.\d+")


def without_keys(value, keys):
    """`value` without the members named in `keys`, at any depth."""
    if isinstance(value, dict):
        return {k: without_keys(v, keys) for k, v in value.items() if k not in keys}
    if isinstance(value, list):
        return [without_keys(v, keys) for v in value]
    return value


def normalized(text, drops):
    """`text` without version numbers and what `drops` match (regexes, then
    JSON member names); JSON one value per line, so that a difference is one
    line and not the whole document."""
    patterns, keys = drops
    try:
        value = without_keys(json.loads(text), set(keys))
        text = json.dumps(value, indent=1, sort_keys=True, ensure_ascii=False)
    except ValueError:
        pass
    text = VERSION.sub(r"\1X", text)
    for drop in patterns:
        text = re.sub(drop, "", text)
    return text


def outputs(path, binary, extra, drops):
    found = {}
    for mode, args in MODES.items():
        r = run(path, binary, ".", "--no-fail", *extra, *args)
        if r.returncode != 0:
            sys.exit(f"{binary} failed in {path} ({mode}):\n{r.stderr}")
        found[mode] = normalized(r.stdout, drops)
    return found


def compare(name, path, binaries, check, drops):
    if check:
        for flags in ([], ["--tests"]):
            r = run(path, "cargo", "check", "--offline", "--quiet", *flags)
            if r.returncode != 0:
                sys.exit(f"{name} does not compile:\n{r.stderr}")
    extra = []
    ridx = os.environ.get("RIDX")
    if name.startswith("index") and ridx:
        r = run(path, ridx, "scip", ".", "--output", "index.scip")
        if r.returncode != 0:
            sys.exit(f"ridx failed for {name}:\n{r.stderr}")
        extra = ["--scip", "index.scip"]
    base, head = (outputs(path, b, extra, drops) for b in binaries)
    differing = [mode for mode in MODES if base[mode] != head[mode]]
    for mode in differing:
        diff = difflib.unified_diff(
            base[mode].splitlines(), head[mode].splitlines(), "base", "head", lineterm="", n=0
        )
        lines = [line for line in diff if not line.startswith(("---", "+++", "@@"))]
        print(f"== {name} · {mode}")
        print("\n".join(lines[:LIMIT]))
    return differing


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("base")
    parser.add_argument("head")
    parser.add_argument("--cases", default="")
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--keep", action="store_true")
    parser.add_argument("--drop", action="append", default=[])
    parser.add_argument("--drop-key", action="append", default=[])
    args = parser.parse_args()
    binaries = [str(Path(b).resolve(strict=True)) for b in (args.base, args.head)]
    cases = corpus()
    names = [n for n in args.cases.split(",") if n] or list(cases)
    root = Path(tempfile.mkdtemp(prefix="rq-compare-"))
    changed = {}
    for name in names:
        src, conf = cases[name]
        path = root / name
        write_project(path, src, conf)
        differing = compare(name, path, binaries, args.check, (args.drop, args.drop_key))
        if differing:
            changed[name] = differing
    print(f"\n{len(names)} cases, {len(changed)} with differences")
    for name, modes in changed.items():
        print(f"  {name}: {', '.join(modes)}")
    if args.keep:
        print(f"projects kept in {root}")
    else:
        shutil.rmtree(root)
    sys.exit(1 if changed else 0)


if __name__ == "__main__":
    main()
