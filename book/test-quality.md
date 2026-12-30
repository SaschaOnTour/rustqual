# Use case: test quality

Coverage is a number; *test quality* is whether the tests actually catch regressions. A 95%-covered codebase with assertion-free tests is worse than a 60%-covered one with sharp ones — the former gives false confidence, the latter is honest about what's checked.

rustqual's Test Quality dimension measures both. It runs static checks on every test function (assertion presence, SUT calls, untested production functions) and — when coverage data is supplied (`llvm-cov`'s JSON export or LCOV) — adds branch-level uncovered-logic detection.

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
| `TQ-004` | Production function has no coverage (requires `--coverage`) |
| `TQ-005` | Untested logic branches — covered function with uncovered lines |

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

Reverse-walk: for every function production code calls, public or not, is there a test (anywhere) that reaches it? A test reaches what it calls, what that calls in turn, and what any of it uses as a value (`items.iter().map(row)`, a dispatch table in a `static`) or through your own `macro_rules!`. It also reaches what the types it handles do in their implementations of foreign traits (`Display`, `Drop`, `From`, …), since nothing calls those by name. A local variable that shares a function's name leads nowhere. A method and a free function of the same name are told apart by how they are called: `x.q()` reaches a method `q`, `q()` or `m::q()` a free function `q`; only a spelling that could be either (`Self::q`, `T::q`, a name handed to a macro) reaches both. An associated function without `self` (`C::q()`) is reached through its type only, and a call through an alias (`use super::q as free; free()`) is the kind of call it is written as. That holds for a test's call through an alias; a production call through one (`use q as renamed; renamed()`) does not make `q` a function production calls, so no finding asks for its test: bare names cannot tell which module's `renamed` the call means, and a wrong guess would invent a finding. A function declared inside another one is reached only if something calls it: what it uses is not used by the function around it, nor by a test it is declared in, and a namesake declared in another body is another function. A call by a bare name that a function outside every body also has still counts for the local one (a known limit: a method call does not say which, and a macro may turn the local function into a method).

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

For TQ-004 and TQ-005, supply coverage data, best as `llvm-cov`'s JSON export (an LCOV file works too):

```bash
cargo install cargo-llvm-cov
cargo llvm-cov --json --output-path coverage.json
rustqual --coverage coverage.json
```

rustqual tells the two apart by their content, whatever the file is called.

The report's file paths are read relative to the working directory, or as given if absolute, and matched against the analysed files, so a report made at the workspace root serves `rustqual crates/core` too. A report that names none of the analysed files is no measurement: rustqual warns, TQ-003 falls back to the call graph and TQ-004/TQ-005 do not run. Functions are matched by where they start, never by what their symbols spell. A JSON export gives each function's line and column (where its header starts, `pub` or `fn`, attributes left out), so a function gets its own runs, also beside a namesake on the same line (`impl T<u8> for B` and `impl T<u16> for B`, a free `q` and a method `q`, two instances of one generic function, whose runs add up). A JSON run belongs to the function whose header, from `pub` or `fn` to the body's `{`, holds where the run starts (`#[async_trait]` and attribute macros that wrap the body start it at the `{`), the innermost one where such spans nest (an `impl` in a `const` block of a signature), whatever its symbol spells; a run that starts in no header belongs to no function, and the functions of a file the export leaves out (`--ignore-filename-regex`) are not read. An LCOV file gives the line only: a record of a Rust symbol counts for a function of its name (`r#q` is `q`) whose header holds that line, and where a namesake's header holds it too, for neither: rustqual says nothing rather than guess (reading the owner out of the symbol was tried and took one function for the other in every way it was tried). A record without a line counts only where the function has no namesake in its file. A linker symbol (what `#[no_mangle]` and `#[export_name]` write) counts only for a `#[no_mangle]` function of exactly that name; an export name may spell anything, so a function `#[export_name]` renames gets no LCOV run at all (also behind a `cfg_attr`, whatever its condition), and the JSON export is the format to use for such code. Two known limits of LCOV: a function that a `cfg` leaves out of the test build takes the run of a namesake a macro writes on its line, and an export name written like a Rust path or a mangled symbol (`"m::q"`) is read as one, its run going to a function `q` on its line. Columns are counted in characters, a byte-order mark left out, as rustc counts them. A record on another line says nothing about a function. Records of one file named twice add up. A function the report has no run for is judged by the call graph (TQ-003) and left out of TQ-004 and TQ-005, since its lines may hold another function's zero; one that never ran counts all its logic as untested, whatever a namesake on the same line ran.

### TQ-004 — uncovered production functions

A `pub fn` whose lines never executed during tests. Differs from `TQ-003` in that it considers *runtime* coverage, not just static call graph: a function might be statically referenced from a test but the test path never executes its body.

### TQ-005 — uncovered logic branches

The most surgical of the test-quality checks. For functions that *are* covered, find the **uncovered lines** and report them as "untested logic". This is where coverage gaps actually hurt: a 95%-covered function whose 5% is the error-handling branch is one production incident away from a regression.

```
⚠ TQ-005  src/auth/login.rs::authenticate (line 48)
            covered: 22/26 lines (84.6%)
            uncovered branches at: 51, 52, 67, 88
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
✗ TQ-001  tests/auth_test.rs::test_login (line 12) — no assertions
✗ TQ-002  tests/parser_test.rs::test_ast (line 38) — does not call any production fn
✗ TQ-003  src/api/handlers.rs::cmd_admin_purge (line 89) — untested
⚠ TQ-004  src/utils/format.rs::pad_left (line 22) — no coverage
⚠ TQ-005  src/auth/login.rs::authenticate (line 48) — 4 uncovered branches
```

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
