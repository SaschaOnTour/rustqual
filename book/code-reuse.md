# Use case: code reuse (DRY, dead code, boilerplate)

DRY findings are usually the highest-signal category in the first run. They're concrete: this function looks like that function, this code is never called, this `From` impl can be `derive`d. Easy to act on, easy to verify, big quality wins for not much work.

rustqual covers four families:

- **Duplicate functions / fragments / match patterns** — same code in multiple places.
- **Dead code** — defined but never used.
- **Wildcard imports** — `use foo::*;` hiding what's actually pulled in.
- **Boilerplate** — patterns the compiler/macros could write for you.

## What goes wrong

- Two functions that are 90% identical with one parameter-change. Someone copied instead of extracting.
- A helper that nobody calls anymore (refactor leftover, or never wired up).
- `use foo::*;` where you only need `foo::Bar` — you've imported 30 names you don't use, and added 30 hidden coupling points.
- Hand-written `impl Display for FooError` that just maps each variant to a string — `#[derive(thiserror::Error)]` does it automatically.

## What rustqual catches

| Rule | Meaning |
|---|---|
| `DRY-001` | Two functions are duplicates (identical, or at least 85% token similarity by default) |
| `DRY-002` | Dead code — function defined but never called or used as a value |
| `DRY-006` | Dead type or constant — declared but nothing refers to it |
| `DRY-007` | Unread field — filled, but never read |
| `DRY-003` | Duplicate code fragment (the same run of at least 3 statements in several functions) |
| `DRY-004` | Wildcard import (`use module::*;`) |
| `DRY-005` | Repeated match pattern across functions (≥3 arms identical, ≥3 instances) |
| `BP-001` | Trivial `From` impl (derivable) |
| `BP-002` | Trivial `Display` impl — semantic: any branch-free, write-only `fmt` body; house idioms declarable via `[boilerplate].accepted_display_idioms` |
| `BP-003` | Trivial getter/setter (consider field visibility) |
| `BP-004` | Builder pattern — consider `derive_builder` or similar |
| `BP-005` | Manual `Default` impl (derivable) |
| `BP-006` | Repetitive match mapping |
| `BP-007` | Error-enum boilerplate (consider `thiserror`) |
| `BP-008` | Clone-heavy conversion |
| `BP-009` | Struct-update boilerplate |
| `BP-010` | Format-string repetition |

## Duplicates

`DRY-001` reports functions with identical normalized bodies as exact duplicates, and functions whose token similarity is at least `similarity_threshold` (default 0.85) as near-duplicates. Similarity is the Jaccard index of the two bodies' token counts, so it ignores token order.

Every pair at or above the threshold is found, however large the project. Exact copies are compared once: if `a` and `b` are identical and `c` is a slightly changed third copy, you get the exact finding for `a`, `b` and one near-duplicate finding naming `a`, `b` and `c`. Markers silence a near-duplicate finding only if they excuse every pair across the two sides: `qual:allow(dry, duplicate)` on `c`, or on both `a` and `b`, or an allow on `a` together with a `qual:inverse` linking `b` and `c`. A marker for the twins `a` and `b` alone leaves `c` reported.

Tests often share their arrange block while testing different things. If that is noisy, give test code a higher floor:

```toml
[tests]
min_tokens = 100
```

For inverse-method pairs (encode/decode, serialize/deserialize) where structural duplication is intentional:

```rust
// qual:inverse(decode)
pub fn encode(input: &Value) -> String { /* … */ }

// qual:inverse(encode)
pub fn decode(input: &str) -> Value { /* … */ }
```

This suppresses the DRY-001 finding without counting against the suppression ratio. One of the two markers is enough; the rules are in the [suppression reference](./reference-suppression.md#qualinversefn--inverse-method-pairs).

## Dead code

`DRY-002` builds a workspace-wide call graph. A function that nobody calls — and isn't a `pub` API entry point — is dead code. A function used as a value (`let f = work;`, `[work]` in a dispatch table) is in use too; a local variable that happens to share its name is not a use of it, wherever it stands. A function named in an attribute is in use as well: `#[serde(default = "port")]`, `#[arg(value_parser = parse_port)]`, and in the strings of the derives that follow serde (borsh, darling, der, schemars, proptest-derive): under a key `default`, `with` or `…_with` (serde's `getter` and `skip_serializing_if` count for serde only: `getter = "state"` is a JavaScript name to wasm_bindgen), or as a call or a path in any other key (`#[proptest(strategy = "small()")]`); a lone word under another key (`rename = "port"`) is a name of something else. So is one the body of a `macro_rules!` names. In test code, code no one sees may call a free function of its file by name: what another crate's macro writes without being handed a name (`suite::test_parser!()`, `cases!("cases.yaml")`) and what `include!` puts in place there, so the free functions of the file's test code count as possibly used; a file of `[tests] helper_paths` counts as test code here. In production such a macro is a doctest of the README or a generated table, which calls nothing of its file.

Functions that only call each other, or only themselves, are dead as well, in production and test code alike. If one of them is public API, only that one is reported: it may have callers outside the workspace, and a `// qual:api` on it settles the others. A name that two functions share is not judged this way, since a call does not say which of them it means.

### Dead code in test code

Test code is judged too (since 1.15.0): a helper no test calls, a fixture type no test builds, a field no test reads is dead like any other, and an LLM that reads the tests takes it for something that matters. The roots of the test build are its entry points: a `#[test]` function (or `#[tokio::test]`, `#[rstest]`, …), a function any other attribute macro stands on (`#[fixture]`, `#[maybe_tokio_test]`, `#[component]`), or one in a module, `impl` or trait such a macro stands on, since the macro may call it; attributes that call nothing (`#[allow]`, `#[cfg]`, `#[inline]`, `#[should_panic]`, …) do not count. What a `proptest!` draws from (`x in small()`) or is configured by (`#![proptest_config(config())]`), and every name in the arguments of a test case (`#[test_case(1 => using check)]`), counts as a use. Test code calling test code is a use, so nothing in test code is ever reported as *used by tests only*. A `// qual:api` excuses nothing there: no consumer outside can call into a test. A name that starts with `_` is deliberately unused, in production and test code alike, as rustc has it (`fn _assert_send<T: Send>() {}`). A derived `PartialEq` reads the fields of a type in test code, as it does for rustc: tests compare through `prop_assert_eq!` and generic helpers the syntax does not see. What `paste!` builds from pieces (`[<check_ $name>]()`) is not seen: mark such a helper `#[allow(dead_code)]`. What a `tests/` folder holds that no test target mounts, such as the inputs of trybuild or compiletest, is not judged: those files are compiled on their own. What they use counts as used by tests, and a `#[test]` there as a test. Which files are test targets is what Cargo builds: rustqual asks `cargo metadata` (see [reference-cli.md](./reference-cli.md#crate-targets)), so a test declared with another `path` (`[[test]] path = "checks/smoke.rs"`) is a test, and with `autotests = false` a file in `tests/` no `[[test]]` names is built by nothing and not judged. Without an answer from cargo the targets are guessed from paths: then such a `[[test]]` is taken for an input nothing builds, which withholds findings, and a file directly in `tests/` is always a test target, also one `autotests = false` leaves unbuilt, which is then judged and may report what its own functions and what it uses; likewise a file in `src/bin/` that `autobins = false` leaves unbuilt is judged as a binary. Where the targets decide a gate, set `cargo_metadata = "required"`. A file the binary or the library mounts is production code, also where a test mounts it as well, the root itself included; so is a file an example mounts; a bench and what it mounts is test code, as the test harness builds benches with `cfg(test)`. Where a module's file lies depends on how its parent is mounted: a file a `#[path]` loads keeps its modules beside it, one mounted plainly in a directory of its name, and a file mounted both ways compiles the modules of each. On an inline `mod`, a `#[path]` gives the directory of its modules, in every build it holds in, and the name where a build goes without it: with `#[cfg_attr(test, path = "mock")] mod backend { mod imp; }` the test build compiles `src/mock/imp.rs`, which is then test code, and a build without tests `src/backend/imp.rs`. A binary's root a test of another package mounts is production code where cargo lists its package; with the path rules it stays test code, as a fixture package does, since the two look alike, so what that binary calls is reported as used by tests only. A `#[path]` counts in every build it is taken in (`cfg_attr(test, path = "…")`, a file only a test build names being test code) and written raw (`r#path`). A `cfg` counts as test code where no build without `test` satisfies it (`cfg(test)`, `cfg(all(test, feature = "x"))`, `cfg_attr(all(), cfg(test))`), not `cfg(any(test, feature = "x"))`. A function only a test build makes a test (`#[cfg_attr(test, test)] pub fn check()`) is an ordinary function without `test`, so it stays production code, and one no build has (`#[cfg(any())] #[test]`) is no test. A test attribute imported under another name (`use std::prelude::v1::test as check; #[check]`) is not recognised (which attribute a name means is a resolver's question, [#95](https://github.com/SaschaOnTour/rustqual/issues/95)), but in test code any attribute macro makes a root.

Code that tests share but that lives outside test code, such as a crate of test helpers, can be named in `[tests] helper_paths`. Code there is checked like production code, its items count as marked `// qual:test_helper`, and what it uses counts as used by tests; see [reference-configuration.md](./reference-configuration.md#tests).

An `#[allow(dead_code)]` or `#[expect(dead_code)]` in force at the function excuses it, with a `reason = "…"` or without, and so does `unused`, the group the lint belongs to. It has to be in force in every build the function is in: test code is in the test build only, so `#[cfg_attr(test, allow(dead_code))]` excuses it, while production code is in both, so that one does not (rustc would warn in a build without `test`). A file mounted twice is excused only where every mount excuses it, and an `allow` on one mount reaches the modules of that mount only. The same holds for types (`DRY-006`) and fields (`DRY-007`).

Two important escape hatches:

```rust
// qual:api — public re-export, callers live outside this crate
pub fn parse_config(input: &str) -> Result<Config> { /* … */ }

// qual:test_helper — only used from tests/, not from src/
pub fn assert_in_range(actual: f64, expected: f64, tol: f64) { /* … */ }
```

`qual:api` and `qual:test_helper` exclude the declaration from `DRY-002` / `DRY-006` / `DRY-007` *and* from `TQ-003` (untested), without counting against `max_suppression_ratio`. Use them on things exported to consumers outside the crate or used only by integration tests. Both markers are verified — see [reference-suppression.md](./reference-suppression.md).

A `use` — plain import or `pub use` re-export — is not a call. It says where a name can be reached from, not that anything reaches for it, so a function whose only mention is its own re-export is dead, and a re-export that is a real entry point for code outside the workspace is what `qual:api` is for. Calls *through* the re-exported name count as calls, by that name, and a renamed import (`use work as perform`) is resolved so that calling `perform` keeps `work` alive. The same holds for a variant import: using `Circle` after `use Shape::*` keeps `Shape` alive, while the unused import alone does not, and neither does a qualified `Kind::Circle` or `Ordering::Less`, which is a use of that type. A re-export reached through its module (`facade::Circle`, `facade::perform()`) counts like a bare use; module or type is told by Rust's naming convention, with declared module names overriding it. All of this matches by bare name: two things sharing a name pool, and the check then errs toward a missed finding, never a false one. Precision beyond that needs a [resolver's index](#items-of-the-same-name).

By default, the dead-code analysis treats a package's `tests/**` files as call-sites — both the analysis-root crate's `tests/**` and each member's `crates/*/tests/**` — so a function used only from integration tests is not dead.

### Items of the same name

A dead `fn len` goes unnoticed as long as anything calls a `len`. The compiler knows which one is meant, and a SCIP index writes that down. [Rust Intelligence](https://github.com/alex09x/rust-intelligence) (`ridx`) records it during `cargo check`; [rust-analyzer](https://rust-analyzer.github.io/) writes an equivalent index:

```bash
ridx scip . --output index.scip            # or: rust-analyzer scip . --output index.scip
rustqual --scip index.scip
```

With the index, rustqual also reports a function, type or constant that nothing uses, or only tests do, although its name is in use elsewhere. The same holds for a [field](#unread-fields) nothing reads. The message then says *its name is in use, but the index finds no use of this item outside itself*: another item has the name, or the item only calls itself. It also no longer calls a `// qual:api` spent because production uses a namesake.

The index does not cover macro bodies, names in format strings, or code behind a `cfg` it was not made for. A name that stands there may be a use, so it still keeps an item quiet, but only one it can mean:

| In such a place | It can mean |
|---|---|
| `println!("{len}")` | a constant, a static, a type without fields |
| `x.len()` | a method |
| `x.len` | a field |
| `len()`, `module::len()` | a free function, a constant, a type |
| `Shape::len()` | what belongs to `Shape`, or to a type `Shape` is another name for |
| `Circle`, after `use Shape::Circle` or `use Shape::*` | the enum `Shape`, too |
| `shapes::Circle`, after `pub use Shape::Circle` | the same |

A link in a doc comment uses nothing. Where such a place is in test code or in an example, only a test can use the item there.

An index describes one build. If your code has several, for other targets or other features, write one for each and pass them all. An item is then unused if none of them shows a use. Write all of them with the same tool: ridx and rust-analyzer need not name an item alike, and where two indexes name it in two ways rustqual cannot tell that they mean one item; it then decides by names, which can miss dead code. With ridx, `--target <triple>`, `--features …` or `--all-features` choose the build. ridx checks the code with the Rust version its driver runs inside (1.100.0 for ridx 0.6.1), so another target has to be installed for that version:

```bash
rustup target add wasm32-unknown-unknown --toolchain 1.100.0
ridx scip . --output index.scip
ridx scip . --target wasm32-unknown-unknown --output wasm.scip
rustqual --scip index.scip --scip wasm.scip
```

With rust-analyzer, a configuration file chooses the build:

```bash
rust-analyzer scip . --output index.scip
echo '{"cargo": {"target": "wasm32-unknown-unknown"}}' > wasm.json
rust-analyzer scip . --output wasm.scip --config-path wasm.json
rustqual --scip index.scip --scip wasm.scip
```

For features it is `{"cargo": {"features": "all"}}`. With one index only, a method may be reported that is used in the other build alone: if `conn` is a `Tls` with one feature and a `Plain` without it, `conn.peer()` is a use of `Plain::peer` in the index, and `Tls::peer` looks dead. The same goes for a function or a type if a `use` behind a `cfg` chooses between two.

Make the index at the root of the workspace (`ridx scip . --output index.scip` there), whatever part of it you analyse: one made for a member lists that member's files alone, and a change in another member (a return type, a feature) gives its names another meaning it cannot show. rustqual does not use such an index and says where to make it; the workspace is found as cargo finds it, from the manifests, so a package a workspace `exclude`s is a workspace of its own. Write the index after the last change, in CI in the same job: one that is cached or committed has a new date and old contents. If a build script writes into `src/`, write the index after the builds, right before rustqual. If a Rust file, a `Cargo.toml`, `Cargo.lock`, `.cargo/config.toml` or `rust-toolchain(.toml)` is newer than the index, rustqual warns and does not use it, nor any other index you passed. Where a checkout or a cache gives every file a new date, `rustqual --stamp-index --scip index.scip` writes `index.scip.stamp` beside the index: JSON with a hash of the index, where its project lies seen from the index, and a hash of every document the index lists (made at the workspace, that is the code of every member) and of every setting cargo reads to build its workspace, as `cargo metadata` describes it (each package's `Cargo.toml` and the roots of its targets: build script, library, binaries, tests, examples, benches; the workspace's `Cargo.toml` and `Cargo.lock`, `.cargo/config(.toml)`, `rust-toolchain(.toml)` and `rust-analyzer.toml` in every package directory and in the project directory and each one above it, and `$CARGO_HOME/config(.toml)`), and where every link in the workspace that leads to a listed document points (an index lists where a link led, not the link, so a link turned to other files changes what a module is; links in hidden folders and in a build's output folder (one with a `CACHEDIR.TAG`) are not looked at, and one that leads to no document, such as a build's `result`, changes nothing). Files are read through links, hidden directories count like any other, what cargo builds into its target directory does not. While those contents are the same, the index is used whatever the dates say; once one differs, is new or is gone, it is not, whatever the dates say (a copy of the index is newer than the code it no longer fits). The stamp says what the index was made from, whoever asks, so it counts for the whole workspace, also if you analyse only a part of it, and a change in a sister package is seen too. A new target (a test, a binary, a build script) changes the stamp, and outdates an index without one; another file the index does not list is judged by names, as code no index was made for. A document the index lists that is gone before the first stamp is refused: the index was made from a file that is no longer there.

Once a stamp stands beside an index, the dates are not trusted any more: a file there that is no stamp of this rustqual (one of an earlier version included), a stamp of another index (the index written again, or restored from a cache without it), or a stamp whose files cannot be read now keeps the index from use, and the warning says why. Stamp again after every indexing, or delete the stamp. Stamp right after indexing: a link turned elsewhere between the two goes unseen. `--stamp-index` refuses an index that is already older than the code, one whose workspace has code outside the indexed folder (a member beside it, a member folder linking there, a `[lib] path` there: an indexer lists no file there; without a stamp such an index is not used where cargo was asked, for the index's own workspace; a module that lies outside the indexed folder by any other way, a `#[path]`, an `include!`, a module file or folder that links there, is seen by neither, so keep the code of the workspace inside it), one that lists a document that is gone, one that knows none of the analysed files, one whose workspace cargo cannot describe or has no `Cargo.lock`, one built with a local package outside the workspace (a `path` dependency beside it, which no document of the index shows), an input that is no regular file or cannot be read, and a stamp path that names one of the indexes given or anything that is not a stamp of this version (a link or a pipe is never opened; an old stamp is not written over either: delete it). It writes each stamp to a new temporary file beside it and then renames it, the stamps of all indexes or none where the disk allows. If the stamp says a file changed and the index written again comes out byte for byte the same (a reworded comment), nothing tells it from a copy of the old one: delete the stamp and stamp again. A stamp does not see what changes a build without changing a file: environment variables such as `RUSTFLAGS`, a toolchain updated in place, the indexer's own options, and what a build script generates or reads: a file it watches with `cargo:rerun-if-changed` and turns into a `cfg` changes what a name means and no stamp sees it. Write the index again after changing one.

An index without a stamp is judged by the dates alone: those of the documents it lists and of the analysed files, and every package's settings and the roots of its targets in the workspace: as `cargo metadata` names them where it was asked, else (and for a package it does not list) the files cargo would find by their paths (`build.rs`, `src/lib.rs`, `src/main.rs`, `src/bin/`, `tests/`, `examples/`, `benches/`), read through links (a link retargeted to a folder of older files is seen by a stamp only); a document the index lists that is gone outdates it, with or without cargo (not one in the default `target` folder of its project, which `cargo clean` removes; a module in a folder named `target` elsewhere counts like any other). The sources of a `path` dependency outside the workspace are none of these: a change there (a return type) can leave an unstamped index in use with meanings that no longer hold. Write the index again after changing such a dependency; `--stamp-index` refuses a workspace built with one. The same goes for an index made from another project, as long as that is still there. An index whose directory is gone counts as moved: with a stamp, its project is where the stamp places it, seen from the index; without one, it is the one directory at or above the analysed one that holds every file the index lists, and where none or several do (a package inside the project may have files of the same names), the index is taken for one of other code and not used. With `--fail-on-warnings` the run then fails. Index and analyse the same directory, too. What lies outside of it, what `exclude_files` leaves out, what a build script generates and what `include!` brings in from a file that does not end in `.rs` is not looked at. A use from there counts only if the index shows it. The same holds for what a derive calls without being given the name, as templates do; in test code, what another crate's macro handed no name or an `include!` writes (also in a test block of a production file) may use any item of its file's test code, so none of them is reported there. `include!` goes by every name the workspace gives it: `include` itself, a name a `use` anywhere gives what ends in one of them (`use std::include as load;`, a chain of them, a re-export), or a macro of the workspace that invokes one, also inside another macro (`assert_eq!(std::include!("a.inc"), 1)`). A macro of the same name elsewhere counts as well, which only withholds findings: which macro a name means where it stands is a resolver's question.

If the analysed code holds a crate the index does not know, for instance a member left out of the workspace, rustqual says so in a note: what that crate uses is judged by names. Index it too.

With rust-analyzer, writing the index takes time and memory: about 10 seconds and 1.5 GB for rustqual itself, one to two minutes and 8 GB for a workspace of 85 crates. ridx records the index while `cargo check` runs, and `--low-memory` runs one compiler at a time. With rust-analyzer, if that is too much, leave out the dependencies. That needs about a quarter of the memory and finds less, since a name that cannot be resolved stays open:

```bash
echo '{"cargo": {"noDeps": true}}' > ra.json
rust-analyzer scip . --output index.scip --config-path ra.json
```

## Dead types and constants

`DRY-006` asks the same question of everything that is not a function: a
`struct`, `enum`, `union`, type alias, `const` or `static` that nothing in the
workspace reaches. References are counted across macro bodies and attribute
arguments too, and a type's own `impl` blocks deliberately do not count —
carrying methods keeps nothing alive, which is the same verdict rustc reaches
with "never constructed".

*Reaches*, not *mentions*: being named is only evidence if whoever named it is
reached in turn. Two types that refer to each other, a ring of three, or the
common shape where the mutual references sit in `impl` methods — none of them
keeps anything alive without an entry point from outside the group. The walk
starts at references made from code that is not itself a candidate (a function
body, a trait), and at declarations that are excused anyway
(`#[allow(dead_code)]`, `qual:api`, `qual:test_helper`), so what those name keeps
its user — one marker on the entry point covers the cluster behind it. Being
`pub` is deliberately not an entry point: a public type nobody in the workspace
uses is exactly the finding, and a library whose consumers live elsewhere says
so with `// qual:api`.

The value over rustc's own `dead_code` lint is the crate boundary: a `pub` type
nobody in the workspace uses is invisible to the compiler. Deliberate
exceptions take `#[allow(dead_code)]`, and a leading underscore (`_Marker`) is
honoured exactly as rustc honours it. Exports — `#[no_mangle]`, `#[used]`,
`#[export_name]`, in either spelling — are exempt without any marker, in both
dead-code checks: their caller is a linker, so having no call site in the
workspace is the normal state. So is what the compiler or the test harness
calls: `#[proc_macro]` and its variants, `#[panic_handler]`,
`#[global_allocator]`, `#[bench]`. And so is what a framework's macro calls from
outside:

- **Other languages:** `#[wasm_bindgen]`, `#[pyfunction]`, `#[pymethods]`,
  `#[pymodule]`, `#[napi]`, `#[nif]`, `#[uniffi::export]`, `#[godot_api]`,
  `#[pg_extern]`
- **Services:** `#[Object]`, `#[ComplexObject]`, `#[Subscription]`,
  `#[graphql_object]`, `#[OpenApi]`, `#[interface]`, `#[dbus_interface]`,
  `#[tool]`, `#[prompt]`
- **Smart contracts:** `#[contract]`, `#[contractimpl]`, `#[near_bindgen]`,
  `#[entry_point]`
- **Start-up and hardware:** `#[entry]`, `#[pre_init]`, `#[exception]`,
  `#[interrupt]`, `#[ctor]`, `#[dtor]`, `#[distributed_slice]`
- **Verification:** `#[kani::proof]`, `#[kani::proof_for_contract]`

On an `impl` block the attribute covers its methods. Handlers you register by
name (`#[tauri::command]`, `#[get("/")]`) are not exempt: one that is missing where
you register them is a finding. A framework that is not listed here takes
`// qual:api` or `#[allow(dead_code)]`.

Traits are out of scope: every `impl Trait for X` names the trait, so a trait
with one implementation would always look used.

Two limits worth knowing. A file rustqual cannot parse is dropped from the
analysis, so anything used only there reads as unused — that affects every
dimension, but types are numerous enough that it shows up here first, so check
stderr for parse warnings before acting on a surprising batch of findings. And
code generated at build time (`include!(concat!(env!("OUT_DIR"), …))`) is not in
the `.rs` set at all; mark what it consumes with `// qual:api` (in test code the
free functions of the file that includes it count as possibly used).

## Unread fields

`DRY-007` reports a named field that is filled and never read. The typical case is
a setting that is parsed and then forgotten: whoever sets it changes nothing, and
nobody tells them. rustc sees this only for private fields inside one crate.

| This reads a field | This does not |
|---|---|
| an access, `config.timeout`, also to call a method on it | a struct literal, `Config { timeout: 5 }` |
| taking it out in a pattern, `let Config { timeout, .. } = c` | an assignment, `config.timeout = 5` |
| `#[derive(Serialize)]`, which writes it out, unless serde skips it | `#[derive(Deserialize)]` |
| an attribute of its type that names it, `#[error("no {path}")]`, or hands it on, `#[error(transparent)]` | counting it up, `self.count += 1` |
| any derive or attribute macro rustqual does not know | `Debug`, `Clone`, `Default` |

A field only tests read is reported as such.

A derived `PartialEq` reads every field, but only if someone compares. With an
[index](#items-of-the-same-name) rustqual sees whether production compares a value
of the type, or of one that contains it: with `==` or `!=`, `contains`, `assert_eq!`
and the like. If it finds nothing, it reports the field and says so. What generic
code does with a value it does not see. So before you remove the field, look for a
cache or a UI framework that gets one and compares it. Without an index such a field
is never reported. Two types of one name count as one here: if production compares
either, neither is reported. What only a test compares is read by tests.

Not reported are fields with a leading `_` or `#[allow(dead_code)]`, those of a
type whose layout counts (`#[repr(C)]`, `transparent`, `packed`, `simd`),
`PhantomData`, `()` and types like `struct Token;`, which hold no value (unless another type has the same name), fields of a type that is itself reported as dead, and fields of
tuples (`.0`). If code outside the workspace reads a field, put `// qual:api` on
the field or on its type. On the type it speaks for the public fields only: nobody
outside can read a private one. `// qual:allow(dry, …)` does not silence the finding.
To switch the check off: `[duplicates] detect_unread_fields = false`.

Without an index a field counts as read if any field of that name is. With one, a
field whose name has no small letter (`ID`) still does, since it looks like a constant
there.

## Code fragments and repeated matches

`DRY-003` finds runs of statements repeated across functions — usually setup boilerplate that should be a helper, or assertion patterns that should be a test utility. Bodies are compared in windows of `min_statements` statements (default 3) that reach `min_tokens`; `min_lines` plays no part. A fragment shared by many functions is one finding naming all of them, and `qual:allow(dry, fragment)` silences it once every pair of places in different functions has a marked end, or lies inside a longer fragment that is marked. A marker counts for a place when it sits within the annotation window above a statement of the matching run that ends at the fragment's first statement there, so two places in one function may need two markers. Example: `a` and `b` share seven statements and `a` carries the marker; if `c` repeats the last three, `c`'s own marker covers its pairs and the marker on `a` covers the pair `a`–`b`, so nothing is reported. Local names are numbered per window, so a run of matching windows is reported even where no single renaming makes the whole run identical.

`DRY-005` finds repeated `match` blocks: identical arms, ≥3 of them, in ≥3 different functions. Classic case is dispatching the same enum to slightly different methods in five places — extract a helper.

## Wildcard imports

`DRY-004` flags every `use foo::*;`. Wildcards hide:

- Which symbols you actually depend on.
- Layer-tunneling (a wildcard re-export can pull in domain types into adapters without it being visible).
- Name collisions when the upstream module adds new symbols.

Replace with explicit imports. If a `prelude::*` is unavoidable (some crates require it), suppress narrowly:

```rust
// qual:allow(dry, wildcard_imports) reason: "diesel requires this prelude for query DSL"
use diesel::prelude::*;
```

## Boilerplate

The `BP-*` rules detect patterns where the compiler or a derive macro could write the code for you. Each finding includes a suggested replacement. Examples:

- `BP-001` `impl From<A> for B { fn from(a: A) -> B { B { x: a.x, y: a.y } } }` → `#[derive(...)]` or struct shorthand.
- `BP-005` Manual `impl Default` that just calls every field's default → `#[derive(Default)]`.
- `BP-007` Hand-written error enum with `From` impls and `Display` mapping → `#[derive(thiserror::Error)]`.

These rarely require thinking — just apply the suggestion and move on. Disable the boilerplate dimension if your project has a reason to avoid derive macros:

```toml
[boilerplate]
enabled = false
```

## Configure thresholds

```toml
[duplicates]
enabled = true
# similarity_threshold = 0.85
# min_tokens = 30

[boilerplate]
enabled = true
```

Most thresholds are tuned to be opinionated by default. Loosen them via `--init` if you want them calibrated to your current codebase metrics.

## What you'll see

```
✗ DRY-001  src/api/users.rs::format_user (line 88)
            duplicate of src/api/orders.rs::format_order (96% similarity)

✗ DRY-002  src/utils/legacy.rs::old_helper (line 12) — dead code

⚠ DRY-004  src/api/handlers.rs uses `use db::*;` (line 4)

✗ BP-001   src/error.rs impl From<io::Error> for AppError — derivable
```

## Suppression

For genuine cases where suppression is right:

```rust
// qual:allow(dry, duplicate) reason: "keeping this duplicate temporarily; consolidating in PR-345"
fn old_path() { /* … */ }

// qual:api — public-API entry, callers outside this crate
pub fn parse(input: &str) -> Result<Ast> { /* … */ }

// qual:test_helper — used only from integration tests
pub fn build_test_config() -> Config { /* … */ }

// qual:inverse(decode)
fn encode(v: &Value) -> Vec<u8> { /* … */ }
```

`qual:api`, `qual:test_helper`, and `qual:inverse` don't count against `max_suppression_ratio`. `qual:allow(dry, …)` does.

Full annotation reference: [reference-suppression.md](./reference-suppression.md).

## Why this matters for AI-generated code

AI agents are particularly prone to copy-paste-with-variation: when asked to "do the same for X", they tend to copy the existing implementation rather than extract a shared abstraction. `DRY-001` and `DRY-003` catch that mechanically. After a few cycles of `rustqual` flagging duplicates, the agent learns to extract; the codebase stays denormalised.

`DRY-002` is the other half of that loop — agents sometimes generate helpers that go unused because they pivoted mid-task. Catching dead code at PR time prevents accumulation.

## Related

- [function-quality.md](./function-quality.md) — IOSP, complexity (where duplication often lives)
- [test-quality.md](./test-quality.md) — `TQ-003` (untested) shares the call graph with `DRY-002`
- [reference-rules.md](./reference-rules.md) — every rule code with details
- [reference-suppression.md](./reference-suppression.md) — `qual:api`, `qual:test_helper`, `qual:inverse`
