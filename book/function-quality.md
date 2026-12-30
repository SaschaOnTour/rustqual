# Use case: function-level quality

Function quality is where most code rot starts. A function that mixes orchestration with logic, or that grows past 60 lines with deep nesting, is the smell that everything else builds on. rustqual catches these mechanically — through IOSP, complexity metrics, and method-shape checks — so the feedback loop runs at every change instead of every six months.

## IOSP — Integration vs Operation

Every function should be either:

- **Integration** — orchestrates other functions. No own logic (no `if`, `for`, `match`, arithmetic, etc.). Just calls and assignments.
- **Operation** — contains logic. No calls into your own project's functions (stdlib and external crates are fine).

A function that does both is a **Violation** — that's the smell to fix. Splitting it gives you one Integration and one or more Operations, each with a single purpose.

An own call is a call of a function the analysed code declares, however it is written: `helper()`, `self.helper()`, `Self::helper()`, `crate::util::helper()`, `super::helper()`, `parser::Parser::new()`. A path is one only through modules of yours, and as the compiler reads it: its first name must be a module declared where the call stands or brought in by a `use` from `crate`, `self` or `super` (also a glob, `use super::*`). So `png::Encoder::new()` inside your `codecs/png.rs` calls the crate `png`, and so do `::png::…`, `core::cmp::max` next to a `mod core`, `io::Error::new` after `use std::io;` and `de::Error::custom` after `use serde::de;`. Nor is an associated function of a type you only implement a trait for (`Vec::new()` beside `impl MyTrait for Vec<u8>`; a type you write an inherent `impl` for, an alias or one a macro declares, is yours, but only the functions you write for it: `Config::default()` of a `#[derive(Default)]` is not) an own call, nor a method call `.new()` when your `fn new()` takes no `self`. An item imported by a crate's name is taken as yours (`use mytool::a; a()` in a binary of your package), since rustqual reads no `Cargo.toml` to tell your crates from others; a *module* so imported (`use mytool::thread; thread::scope()`) reads like another crate's and its calls are not counted. A `use` in a block hides a function of that name declared around it; a glob `use` does too, unless it comes from `std`, `core` or `alloc` or its path starts with a type (`use Kind::*`). A call is read however it is written: `(helper)(x)`, `(&helper)(x)`, `<Parser>::new()`, `r#helper()`, and through an import or an alias (`use crate::util::helper as run; run()`); a parameter, a `let`, a closure parameter or a binding of `for`, `match` or `if let` named like a function is a value, and calling it is no own call. A call to a function that is itself no violation is excused when the leaf reclassification runs. Which function a call reaches is decided once, and `qual:recursive` and the `dot` graph read the same answer: the path names a module, read from the module tree crate by crate (`#[path]` included), and the function that module declares under the name, so a bare `helper()` never means another crate's `helper` and `inner::a()` inside `outer` is `outer::inner::a`; a type in front stays part of the name, so `Ext::connect()` is not your free `connect()`. Only where the module named declares no such function (a re-export) does any safe function of that name excuse the call. A call through a `type` alias (`type Alias = S; Alias::a()`) is not followed. A call through a trait (`<S as T>::a()`) is an own call only where the same call without the trait is one; it may reach every function of its name and is excused, since which `impl` or default answers is the compiler's choice: a violating `impl` it calls is not blamed for it, and an unmarked cycle through it is not found, while a cycle of functions marked `qual:recursive` may run through it. A call of an `extern` function or of what a module re-exports from `std`, `core` or `alloc` (`ffi::abs()`, `compat::max()`), or one no analysed function answers (a callback parameter), calls nothing rustqual judges and is excused. A method call is matched by its name, since rustqual does not know the receiver's type: `self.state.load()` on an `AtomicUsize` counts as a call of your `Config::load`, and if that one is a violation, so is the caller; `// qual:allow(iosp)` is the answer until calls are resolved with the SCIP index.

A function declared inside another one (`fn outer() { fn inner() { … } inner(); }`) is a function of its own: it is classified, measured and reported on its own, and so are the methods of an `impl` written in a body. `outer` is measured without it, its length included (the lines of `inner`'s body are `inner`'s); calling `inner` is an own call like any other.

```rust
// Violation: mixes orchestration and logic
pub fn process_order(order: Order) -> Result<Receipt> {
    let total = order.items.iter().map(|i| i.price).sum::<f64>();   // logic
    let discount = if order.is_premium { 0.1 } else { 0.0 };         // logic
    let final_total = total * (1.0 - discount);                       // logic
    let receipt = generate_receipt(&order, final_total)?;             // call
    save_receipt(&receipt)?;                                          // call
    Ok(receipt)
}

// After refactor: one Integration, two Operations
pub fn process_order(order: Order) -> Result<Receipt> {
    let total = calculate_total(&order);
    let receipt = generate_receipt(&order, total)?;
    save_receipt(&receipt)?;
    Ok(receipt)
}

fn calculate_total(order: &Order) -> f64 {
    let raw = order.items.iter().map(|i| i.price).sum::<f64>();
    let discount = if order.is_premium { 0.1 } else { 0.0 };
    raw * (1.0 - discount)
}
```

### Leniency rules

Out of the box, IOSP is forgiving where it matters:

- **Closures and async blocks** don't count as logic. `.map(|x| x.foo())` is fine inside an Integration.
- **For-loops over delegation** — a `for x in xs { handler(x) }` is treated as orchestration, not logic.
- **Match-as-dispatch** — a `match` whose every arm is a single delegation call is orchestration. Add a guard or any logic to one arm and it becomes a Violation.
- **Trivial self-getters** (`fn name(&self) -> &str { &self.name }`) are excluded from own-call counting.
- **`#[test]` functions** are exempt from IOSP — assertions are logic by nature.

Tighten with `--strict-closures` / `--strict-iterators` if you want closures and iterator chains to count as logic.

## Complexity

IOSP shapes the *structure* of functions; complexity caps the *size* of each piece. These checks apply to every function, whatever IOSP makes of it, a trivial one included. The defaults are deliberate:

| Rule | Default | What it catches |
|---|---|---|
| `CX-001` | cognitive ≤ 15 | Hard-to-read control flow (deep nesting + boolean combinators). Cognitive penalises nesting more than cyclomatic does. |
| `CX-002` | cyclomatic ≤ 10 | Decision-point density. |
| `CX-003` | magic number ≤ 0 | Bare numeric literals outside `const`/`static`. Forces named constants. A function that only gives back a fixed value names it, too: `fn port() -> u16 { 8080 }`. Fixed are literals, constants and what is made of them with `Type { … }`, a variant such as `Some(…)`, `Type::new(…)`, `Type::default()`, `Type::from(…)`, `Type::from_…(…)` or `Type::with_…(…)`, arrays or `vec![…]`. Not fixed are a parameter, a `const` generic of the function or of its `impl` or trait, what a free function gives back, a call such as `Instant::now()` or `TcpListener::bind(…)`, and a call to a function of the workspace, `Type::new(…)` included: the function is no longer trivial then. |
| `CX-004` | length ≤ 60 lines | Function size. |
| `CX-005` | nesting ≤ 4 levels | Pyramid-of-doom guard. |
| `CX-006` | `detect_unsafe = true` | `unsafe { … }` blocks. An `unsafe fn` counts through the blocks in it: since edition 2024 the compiler asks for one around each unsafe operation there, too. Use `// qual:allow(unsafe)` for genuine FFI. |
| `A20` | `detect_error_handling = true` | `.unwrap()`, `.expect()`, `panic!`, `todo!`, `unreachable!`, `unimplemented!` in production code. |

Configure thresholds in `rustqual.toml`:

```toml
[complexity]
enabled = true
max_cognitive = 15
max_cyclomatic = 10
max_function_lines = 60
max_nesting_depth = 4
detect_unsafe = true
detect_error_handling = true
allow_expect = false   # set true to permit .expect() but still flag .unwrap()
```

`--init` calibrates these to your current metrics so the initial run produces actionable findings, not aspirational ones.

### Test-aware

`A20` and `CX-003` skip test functions (`#[cfg(test)]`, `#[test]`, `#[tokio::test]`, `#[rstest]`, `#[test_case]`, `#[proptest]`, `#[wasm_bindgen_test]`, any `…::test`) and files in a package's `tests/**` directory — the analysis-root crate's `tests/**` and each member's `crates/*/tests/**` alike. Asserting on `.unwrap()` in a test is fine; it's panicking in production that matters. A statement only a test build has counts as test code, too: `#[cfg(test)] let x = read().unwrap();` in a production function. So does a `#[cfg(test)]` arm of a `match`, element of an array or a tuple, or field of a struct literal. Logic and calls in such a part do not make the function an IOSP violation, since production never runs them. The other complexity checks (`CX-001`, `CX-002`, `CX-004`, `CX-005`, `CX-006`) apply to test code as well.

## Method-shape checks

Beyond IOSP and complexity, rustqual flags structural smells at the method level. These are part of the **structural binary checks** under SRP/Coupling:

| Rule | What it means |
|---|---|
| `SLM` | **Selfless method** — takes `self` but never references it. Should be a free function or associated function. |
| `NMS` | **Needless `&mut self`** — declares mutable receiver but never mutates. Tighten the signature to `&self`. |
| `BTC` | **Broken trait contract** — a method in an `impl Trait` block is a stub (`todo!`, `unimplemented!`, or `panic!("not implemented")`). The trait is unimplemented in spirit. |

Configure under `[structural]`:

```toml
[structural]
enabled = true
# check_btc = true
# check_slm = true
# check_nms = true
```

## Parameter sprawl

`SRP-003` flags functions with too many parameters (default: > 5). The fix is usually a context struct:

```rust
// Flagged
fn render(width: u32, height: u32, dpi: u32, theme: Theme,
          locale: Locale, watermark: Option<&str>) { /* … */ }

// Better
fn render(opts: &RenderOptions) { /* … */ }
```

## What you'll see

```
✗ VIOLATION   process_order (line 48) [MEDIUM]
                IOSP — function mixes orchestration with logic
                CX-001  cognitive=18 > 15
                CX-004  length=72 > 60

⚠ SLM         dispatch (line 124) — takes &self but never uses it
```

`--findings` gives one finding per line for piping; `--verbose` shows every function with its full metrics.

## Suppression for legitimate exceptions

For functions you genuinely cannot refactor right now (legacy entry points, generated code, FFI shims):

```rust
// qual:allow(iosp) — match-dispatcher; arms intentionally inlined for codegen
fn dispatch(cmd: Command) -> Result<()> { /* … */ }

// qual:allow(complexity, max_cyclomatic=20) reason: "large lookup table; splitting hurts readability"
fn rule_table() -> &'static [Rule] { /* … */ }

// qual:allow(unsafe) — FFI boundary, audited 2026-Q1
fn raw_call() -> i32 { unsafe { ffi::call() } }
```

Suppressions count against `max_suppression_ratio` (default 5%) so they can't silently take over the codebase. `unsafe`-specific suppression has a separate path that doesn't count against that ratio.

Full annotation reference: [reference-suppression.md](./reference-suppression.md).

## Why IOSP for AI-assisted code

AI agents tend to inline everything — they have no internal pressure to decompose. IOSP makes that pressure mechanical: the agent writes a god-function, rustqual marks it, the agent reads the finding and splits. That converges the loop on small, single-purpose functions instead of "works but unmaintainable" code that passes tests and clippy but rots over months.

Background on the principle itself: [flow-design.info](https://flow-design.info/) — Ralf Westphal's original write-up on Integration Operation Segregation.

## Related

- [module-quality.md](./module-quality.md) — when too many functions cluster into one module
- [test-quality.md](./test-quality.md) — assertion density, untested functions
- [code-reuse.md](./code-reuse.md) — duplicates and dead code
- [reference-rules.md](./reference-rules.md) — every rule code with details
- [reference-configuration.md](./reference-configuration.md) — every config option
