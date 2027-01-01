# Use case: test quality

Coverage is a number; *test quality* is whether the tests actually catch regressions. A 95%-covered codebase with assertion-free tests is worse than a 60%-covered one with sharp ones — the former gives false confidence, the latter is honest about what's checked.

rustqual's Test Quality dimension measures both. It runs static checks on every test function (assertion presence, SUT calls, untested production functions) and — when coverage data is supplied (`llvm-cov`'s JSON export) — adds branch-level uncovered-logic detection.

## What goes wrong

- **Tests without assertions.** `#[test] fn it_works() { run_thing(); }` exercises code without checking anything. Coverage looks great, real coverage is zero.
- **Tests that don't call the SUT.** A test in `src/auth/tests/login.rs` that only constructs values and asserts on them — but never calls `login()` — isn't testing anything in `auth`.
- **Untested production functions.** A `pub fn` with no test anywhere — neither unit, nor integration — slipped through the review.
- **Uncovered logic branches.** A function is "tested" but the `else` arm of its main `if` was never executed.

## What rustqual catches

| Rule | Meaning |
|---|---|
| `TQ-001` | Test function has no assertions |
| `TQ-002` | Test function does not call any production function |
| `TQ-003` | Production function is untested (no test anywhere calls it) |
| `TQ-004` | Production function, public or not, that never ran (requires `--coverage`) |
| `TQ-005` | Untested logic: all logic of a function that never ran, and logic that never ran in one that did (requires `--coverage`) |

`TQ-001`, `TQ-002`, `TQ-003` are static and run on every analysis. `TQ-004` and `TQ-005` need coverage data.

## Static checks

### TQ-001 — assertion-free tests

A test is anything with `#[test]`, `#[tokio::test]`, etc. rustqual scans the function body for:

- `assert!`, `assert_eq!`, `assert_ne!`, `debug_assert*!` (and configurable extras via `extra_assertion_macros`)
- Custom prefixes — anything starting with `assert*` or `debug_assert*` matches

An item the test declares counts if the test names it: a local function it calls or hands to a macro, a local type whose value it makes. A local function nothing names never runs, so an assertion in it is not the test's. A trait `impl`, a `const`, a `static` and a `macro_rules!` count with the test whether named or not, as they do for TQ-002. A local function nothing names counts never, whatever its name or lint level: a compile-only test is marked as below.

If none are present, `TQ-001` fires. The fix is usually to add an assertion; if the test exists for compile-time/typecheck reasons only, mark it:

```rust
// qual:allow(test_quality, no_assertion) reason: "compile-time check only, no runtime assertion needed"
#[test] fn signatures_compile() {
    let _: fn(&str) -> Result<Ast> = parse;
}
```

### TQ-002 — tests without SUT

A test that constructs values and asserts on them but never calls a production function. Usually a hint that:

- the test is testing the test fixtures, not the system under test, or
- the SUT call moved out during a refactor and the test stayed.

The check looks at all calls in the test body, also those a macro of yours makes, at functions the test uses as a value (`for f in [parse, parse_fast] { … }`) and at your types it builds, matches on or names (`let c: Config = toml::from_str(…)`), and verifies that at least one is declared in the analysed code. A test helper of yours counts as well.

### TQ-003 — untested production functions

Reverse-walk: for every function production code calls, public or not, is there a test (anywhere) that reaches it? The walk starts from the tests and from every function of test code something unseen may run: one an attribute stands on (`#[fixture]`, `#[ctor]`), one a trait implements, the `main` of a test target without the harness, and one excused from the dead-code check (`#[allow(dead_code)]`, an export, a file whose test code a macro or an `include!` may call into). Any other helper is reached through a caller or not at all: a helper no test calls tests nothing, however it calls itself or another one, whichever checks are on. A `static` of test code the linker keeps (`#[used]` in a constructor table, `#[global_allocator]`) runs what it holds, in a body too. A `const` or `static` of test code, of `[tests] helper_paths` or of a body is reached through its name only; one in a test's own body is part of the test (a known limit: an unused `const F: fn() -> u8 = compute;` there counts as the test reaching `compute`). A test reaches what it calls, what that calls in turn, and what any of it uses as a value (`items.iter().map(row)`, a dispatch table in a `static`) or through your own `macro_rules!`. It also reaches what the types it handles do in their implementations of foreign traits (`Display`, `Drop`, `From`, …), since nothing calls those by name. A local variable that shares a function's name leads nowhere. A method and a free function of the same name are told apart by how they are called: `x.q()` reaches a method `q`, `q()` or `m::q()` a free function `q`; only a spelling that could be either (`Self::q`, `T::q`, a name handed to a macro) reaches both. An associated function without `self` (`C::q()`) is reached through its type only, and a call through an alias (`use super::q as free; free()`) is the kind of call it is written as. A call of a name some `use … as` in the workspace gives is a possible call of every original of that name: which item an alias names where it stands is a resolver's question. So a test reaching `f()` after `use crate::compute as f` tests `compute` (and any other original of an `f`), while a production call through an alias asks for no test, and a function named like an alias (`fn helpers` beside `use crate::util as helpers`) is not asked for one either (known limits: missed findings only). A function declared inside another one is reached only if something calls it: what it uses is not used by the function around it, nor by a test it is declared in, and a namesake declared in another body is another function. A call by a bare name that a function outside every body also has still counts for the local one (a known limit: a method call does not say which, and a macro may turn the local function into a method).

Three escape hatches:

```rust
// qual:api — public-API entry, callers live outside this crate
pub fn parse_config(input: &str) -> Result<Config> { /* … */ }

// qual:test_helper — used only from tests/
pub fn build_test_session() -> Session { /* … */ }

// qual:allow(test_quality, untested) reason: "initialised at startup, untestable in isolation"
pub fn install_signal_handlers() { /* … */ }
```

`qual:api` and `qual:test_helper` don't count against `max_suppression_ratio`. They mirror the same annotations under DRY-002 (dead code), since a function that's untested *and* unused is usually one finding category, not two.

## Coverage-based checks

For TQ-004 and TQ-005, supply coverage data as `llvm-cov`'s JSON export:

```bash
cargo install cargo-llvm-cov
cargo llvm-cov --json --output-path coverage.json
rustqual --coverage coverage.json
```


The report's file paths are read relative to the working directory, or as given if absolute, and matched against the analysed files, so a report made at the workspace root serves `rustqual crates/core` too. A report that gives none of the analysed functions a run is no measurement: rustqual warns, TQ-003 falls back to the call graph and TQ-004/TQ-005 do not run. Functions are matched by where they start, never by what their symbols spell: the export gives each function's line and column (where its header starts, `pub` or `fn`, attributes left out), so a function gets its own runs, also beside a namesake on the same line (`impl T<u8> for B` and `impl T<u16> for B`, a free `q` and a method `q`, two instances of one generic function, whose runs add up), and `#[no_mangle]`, `#[export_name]` or a `cfg` change nothing. A run belongs to the function whose header, from `pub` or `fn` to the body's `{`, holds where the run starts (`#[async_trait]` and attribute macros that wrap the body start it at the `{`), the innermost one where such spans nest (an `impl` in a `const` block of a signature); a run that starts in no header belongs to no function, and the functions of a file the export leaves out (`--ignore-filename-regex`) are not read. Columns are counted in characters, a byte-order mark left out, as rustc counts them. Records of one file named twice add up. A function the report has no run for is judged by the call graph (TQ-003) and left out of TQ-004 and TQ-005, since its lines may hold another function's zero; one that never ran counts all its logic as untested, whatever a namesake on the same line ran.

The report is read once per run, so one arriving through a pipe (`--coverage /dev/stdin`) is measured like a file; watch mode reads the report again on every run, from a file only (one replaced by another of the same time is new, a deleted one or a directory says so; a pipe or a device is not opened, since it would block the run until something writes to it and give its text once: the run goes on without a measurement and says why, as for a missing report), and stops a run handed LCOV as the first run does, also one that is no UTF-8 text (a NUL byte included, as UTF-16 gives), which is never repaired, since a repaired path may name another file. A source file written after the report has lines and columns the report does not know: its data is left out, with a warning that names the file and says to run the coverage again, so a zero of code that has moved is no finding. A `qual:allow(test_quality, uncovered)` marker is judged stale only where every function it reaches that is no test got a run from the report: without a report, in a file left out of it, or above an `impl` whose method a test build compiles out, nothing could have found the finding it excuses. A `qual:allow(test_quality, untested_logic)` marker is never judged stale: that a piece of logic ran is more than a report of where code began can show (`a? + b?` begins both operands and may never add them), and a stale marker would be made of that guess. Branch coverage may judge it again (#97). The report's time is the time its file was last written, so a report copied, downloaded or piped in counts as written then; an old one handed over that way is read against the code as it is, and only a place the source no longer has drops its data. The summary says `measured` only where some analysed function got a run from the report (a run of 0 included), never just because the report parses.

A known limit: a closure in the body of a function declared inside another function's signature (`fn q(_: [u8; { impl S { fn z() { let f = || 2; … } } 1 }])`) starts in no span but `q`'s, so its run counts for `q`. That can only hide a finding.

### From LCOV

Up to 1.13, rustqual read LCOV too. An LCOV file gives a line and a symbol for each function, and which function wrote a symbol depends on the build: a `cfg` that leaves one out, `#[no_mangle]` or `#[export_name]` that rename one, a macro that writes a namesake on the same line. Every rule for telling them apart took one function for another somewhere, and a run of 0 given to the wrong function is a false finding. A JSON export says where each function starts, which no build changes.

A run handed an LCOV file stops with exit code 2 and says what to write instead; a report that is missing is a warning, as before. With `cargo llvm-cov`, write the export instead of the LCOV file; one test run can write both, if another tool reads LCOV:

```bash
cargo llvm-cov --no-report nextest
cargo llvm-cov report --json --output-path coverage.json   # for rustqual
cargo llvm-cov report --lcov --output-path lcov.info       # for other tools
```

`grcov` and `cargo-tarpaulin` write no such export. With rustc's source-based coverage (`-C instrument-coverage`, which grcov reads), `llvm-cov export` writes it from the same profile: `llvm-profdata merge -sparse *.profraw -o coverage.profdata`, then `llvm-cov export -format=text -instr-profile=coverage.profdata --object <each test binary> > coverage.json`. Otherwise run without `--coverage`: TQ-003 then follows the call graph, and TQ-004 and TQ-005 do not run.

### TQ-004 — uncovered production functions

A production function, public or not, that the report says never ran (its run count is 0). Differs from `TQ-003` in that it considers *runtime* coverage, not just static call graph: a function might be statically referenced from a test but the test path never executes its body. Only the function's own count decides: another function on the same line that ran changes nothing.

### TQ-005 — uncovered logic branches

The most surgical of the test-quality checks: the **logic that never ran**, reported as "untested logic". In a function that never ran, that is all of its logic (TQ-004 reports the function as well); in one that ran, each piece is judged on its own. This is where coverage gaps actually hurt: a 95%-covered function whose 5% is the error-handling branch is one production incident away from a regression.

`llvm-cov` counts code, not keywords, and a `?` in the region of its way out, so a piece of logic is asked where the code it waits for runs, at the places below in turn; the first place the export counts decides, a count of 0 untested:

| Logic | Asked at |
|---|---|
| `if`, `while` | the condition |
| `match` | the scrutinee |
| `for` | the iterator |
| `loop` | where its first statement that evaluates something begins, then the keyword |
| `?` | its operand |
| an operator that needs both operands (`+`, `==`, …) | the right operand, then the left one |
| `&&`, `\|\|` | the left operand only, since the right one may not run |

Each of these places is read the same way: a call at its last argument, then where it starts (`x?.checked_add(1)` runs the `1` only once `x` was `Some`); a block at its first statement that evaluates something (a `let` without a value and an item are passed over; the statements under a `cfg` (or a `cfg_attr` that gives one), which the build may leave out, and the statement macros, which may expand to nothing, that stand before it are asked as one (an item between them ends that run), only for a run inside them, then that statement, then where each macro stands); parentheses and `let`, `if`, `match` and `?` expressions inside; a closure, an `async` or a `const` block never, since they count their calls or nothing; a macro where it stands, then, as nothing in a macro has a place of its own, only a run anywhere inside it counts; an expression is asked where it starts after its attributes. The first place the export counts decides: a zero says the code there never ran, so `a? + b?` is untested where `b` never ran, and a run says it did. As the places come opposite to the code's order, a zero after a place that ran is never read. A `loop` decides on nothing, it ran once its body was entered, so it is asked where its first statement begins, not at its last argument. So `if method == "fmt" && args.len() == 1` is untested logic when `method` was never `"fmt"`, although its line ran, and `x? + 1` is when `x` was always `None`. Where the export counts places but none of these, nothing is known and nothing is reported: the line's count may be other code's, a branch's zero on the line of an `if` that ran. Only an export without places at all leaves the line to decide. The finding names the line of the keyword or operator.

Known limits, each a missed finding only: a zero inside a macro (`if id!(flag)`) is not taken for one; a method call without arguments and a closure as the last argument are asked where the call starts, which may have run when the call did not; `1 + x?` and `x? + const { 1 }` where `x` was always `None` are not judged, since the addition has no place of its own and `x` ran; an `if` whose condition is a closure call, a `const` block or a macro, on a line whose branch never ran, is not judged; code that may leave early (a `?`, a `return`, a macro, a panic, a cancelled `.await`) and ran at the place asked looks to the report like code that finished; eight runs of statements the build may leave out, each ended by an item (`#[cfg(not(test))] let y = b; const _: u8 = 0;` eight times), take every place before the statement after them.

```
$ rustqual . --coverage coverage.json
  Test Quality: 84.0%  (1 uncovered, 3 untested logic)
  src/lib.rs:105  TQ_UNTESTED_LOGIC  partial_and  in partial_and
  src/lib.rs:113  TQ_UNCOVERED  never  in never
  src/lib.rs:115  TQ_UNTESTED_LOGIC  partial_match  in partial_match
  src/lib.rs:120  TQ_UNTESTED_LOGIC  ternary_like  in ternary_like
```

Every format names the function; which logic never ran is listed by `--verbose` and the HTML report:

```
$ rustqual . --coverage coverage.json --verbose
  ⚠ partial_and (src/lib.rs:105) — TQ-005 Untested logic
    comparison at line 106
```

## Configure

```toml
[test_quality]
enabled = true
# extra_assertion_macros = ["verify", "check", "expect_that"]
```

For projects with custom assertion DSLs (`mockall`, `proptest`, in-house frameworks), add the macro names to `extra_assertion_macros` so TQ-001 doesn't flag tests using them.

## What you'll see

```
$ rustqual . --coverage coverage.json
  Test Quality: 82.1%  (1 no SUT, 1 uncovered, 3 untested logic)
  src/lib.rs:105  TQ_UNTESTED_LOGIC  partial_and  in partial_and
  src/lib.rs:113  TQ_UNCOVERED  never  in never
  src/lib.rs:115  TQ_UNTESTED_LOGIC  partial_match  in partial_match
  src/lib.rs:120  TQ_UNTESTED_LOGIC  ternary_like  in ternary_like
  src/lib.rs:129  TQ_NO_SUT  more::calls_nothing  in more::calls_nothing
```

`--explain <RULE-ID>` says what each rule means, `--findings` adds the column to each place.

## Strategy

The TQ rules form a ladder, lightest to strictest:

1. **TQ-001 / TQ-002** — fix first. Cheap, mechanical, eliminates fake tests.
2. **TQ-003** — second. Either write a test, mark `qual:api`, or delete the unused function.
3. **TQ-004** — once you have coverage in CI. Catches functions that compile but never run.
4. **TQ-005** — top of the ladder. Forces real branch-level testing.

Most teams sit at level 2-3 and turn 4-5 on as the coverage culture matures. The dimension's quality score reflects all five, weighted; you don't have to enable every check on day one.

## CI integration

```yaml
- run: cargo install rustqual cargo-llvm-cov
- run: cargo llvm-cov --json --output-path coverage.json
- run: rustqual --coverage coverage.json --format github
```

Inline PR annotations show *exactly which test* lacks an assertion or *which production function* is uncovered. The agent or developer can fix the specific gap rather than guess from a coverage percentage.

## Why this matters for AI-generated code

AI agents are notorious for generating tests that exercise code without checking it — `let result = foo(); println!("{result:?}");` looks like a test, passes the type-checker, and bumps the coverage number. `TQ-001` catches that mechanically every PR.

Pair it with the agent instruction file pattern from [ai-coding-workflow.md](./ai-coding-workflow.md):

> Every test function must contain at least one assertion (`assert!`, `assert_eq!`, etc.).
> For public-API functions that are intentionally untested in this crate, mark with `// qual:api` instead of writing a stub test.

The agent self-corrects; reviewer time goes to the actual logic, not to spotting fake tests.

## Related

- [function-quality.md](./function-quality.md) — IOSP and complexity for the production code being tested
- [code-reuse.md](./code-reuse.md) — `DRY-002` (dead code) and `TQ-003` (untested) share the call graph
- [ai-coding-workflow.md](./ai-coding-workflow.md) — agent instruction template that includes assertion rules
- [reference-rules.md](./reference-rules.md) — every rule code with details
- [reference-suppression.md](./reference-suppression.md) — `qual:api`, `qual:test_helper`, `qual:allow(test_quality, …)`
