# Reference: CLI flags

```
rustqual [OPTIONS] [PATH]
```

`PATH` defaults to `.`. Run from the project root so architecture globs (`src/**`) match.

`PATH` may also be one file, as an editor hook passes it: `rustqual src/parser.rs` from the project root names the file as the run over the project does, and measures it against the same limits. What only other files can say is not known to such a run:

- Whether the file is test code: a module made test-only by its parent (`#[cfg(test)] mod checks;` in another file) is measured as production code, and so is a file Cargo builds as an integration test (`tests/check.rs`) where `cargo metadata` does not answer (with it, the file is the test target it is). Their `#[test]` functions are still tests, but helpers and the file length get the production limits, so such a run can report more than the run over the package (less only where `[tests]` sets a limit stricter than production's). The path alone cannot tell: a package may sit under a `tests/` directory, a module may be called `tests`. A `#![cfg(test)]` in the file itself is seen. To measure a test file as the package run does, run rustqual on the package.
- Calls into other files are not seen, so the dead-code checks report what only other files use, unless a `--scip` index says otherwise.
- A file named on the command line is analysed even when `exclude_files` covers it.
- Name the file from the project root, as above. Named by an absolute path or from elsewhere, its path is as typed: layer globs relative to the project do not match it, and the module a coupling row names is counted from the path's last `src/` (a file in a nested `src/` directory or under `tests/` may get another one than in the run over the project).

## Crate targets

Which files are the roots of a library, a binary, a test, an example, a bench
or a build script decides what is test code, what is nameable from outside a
library and where module trees start. rustqual asks Cargo: it runs `cargo
metadata --no-deps --offline` for the `Cargo.toml` at or above `PATH`, which
needs no network and writes no `Cargo.lock`, and gives up after 30 seconds. So
`[lib] path`, `[[bin]]`, `[[test]] path = …`, `autotests = false` and the like
count as Cargo reads them, and the `dead_code` level of a package's
`[lints.rust]` (or `[workspace.lints]` through `lints.workspace = true`) is where
each of its targets starts: `dead_code`, or the group `unused`, whichever has the
higher `priority` (with the same one, `dead_code`, as cargo passes it last; a `forbid` of either holds;
`dead-code` is `dead_code`; where both spellings stand, the higher priority, at
the same one the more permissive). In a run over one file, the package nearest
the file decides, and the file is placed in it however it is named (relative or
absolute). A root cargo lists is the target it is wherever it lies (a `[[bin]]`
in `tests/` is production code, and `[[test]] path = "checks/src/lib.rs"` makes
no package `checks`, nor does a `checks/src/main.rs` beside it where no
`Cargo.toml` stands in `checks`), and a build script has no test build.
Targets and package folders are read where the walk reads them: a folder
through links (a member folder linking elsewhere in the workspace, a test in a
linked folder), a file by the name cargo gives it, with its modules beside
that name, as rustc finds them (a `tests/smoke.rs` linking to `ui/real.rs`
mounts `tests/cases.rs`); a run over one file belongs to the package it is
written in, with that package's lint level, wherever a link leads. A run over a
directory whose files Cargo places by a package outside it cannot name that
package's targets, modules and lint level: a directory inside a package that
holds no package of its own (`rustqual src`), one that holds a target of a
package outside it (a `[lib] path = "extra/lib.rs"` beside a member in
`extra/`). `auto` warns and uses the paths, `required` stops; analyse the
package folder. A directory holding packages (`crates/`) is theirs; a module
the package around mounts into it by `#[path]` is judged there without that
package's lint level, since which file a package mounts is known only from
its own files. A target cargo lists is the target it is and starts at the
lint level of the package that declares it, wherever its file lies: in the
folder of another package (`[[test]] path = "checks/src/lib.rs"` beside
`checks/Cargo.toml`), in a sibling package, behind a linked folder; where
several packages declare one root at different levels, the most permissive
counts. Known limits: the file a link to a target leads to, under its own
name, and a second link to it are not that target; a module in a linked
folder is read where the link leads, since the walk enters no linked folder,
and judged there; a
run over one file that a nearer project stands around is answered for that
project, which may not know the target an outer package declares (analyse the
outer package's folder); a `.rs` file a test module brings in with
`include!` is judged as a file of its own, outside that module's test build;
and a file that a nested project cargo does not list builds as its library
while a package declares it as a test is judged as that test alone, since
what the nested project builds is not in the metadata. A
package cargo does not list (a nested project, a
vendored crate, where its `Cargo.toml` stands) and a run without a
`Cargo.toml` above it are read from the paths: `src/lib.rs`, `src/main.rs`, `src/bin/*`, and the files directly in a
package's `tests/`, `examples/` and `benches/`. The paths guess: a file in
`tests/` that `autotests = false` leaves unbuilt, or one in `src/bin/` that
`autobins = false` does, is judged as a target, which can report what nothing
builds. Where the targets decide a gate, use `"required"`.

`cargo_metadata = "auto"` (the default) warns and uses the paths where cargo
fails (a broken manifest, a missing toolchain); `"required"` stops the run with
exit code 2 then; `"off"` never asks for the targets. A SCIP stamp
(`--stamp-index`) is written and checked through `cargo metadata` in every
mode, and a stamped index is not used where cargo cannot answer; an index
without a stamp is judged by the dates of what cargo names where it was asked
(else by the paths), and, where cargo was asked, not used where code of its
workspace lies outside the indexed folder. The JSON summary says where the targets
came from (`crate_targets`: `cargo` or `paths`). Watch mode asks again on every
run.

## Output and verbosity

| Flag | Description |
|---|---|
| `-v`, `--verbose` | Show every function with metrics, not just findings. |
| `--findings` | One finding per line: `file:line category detail in fn_name`. Useful for piping. |
| `--format <FMT>` | Output format. One of: `text` (default), `json`, `github`, `dot`, `sarif`, `html`, `ai`, `ai-json`. See [reference-output-formats.md](./reference-output-formats.md). |
| `--json` | Shortcut for `--format json`. |
| `--suggestions` | Show refactoring suggestions for IOSP violations. |

## Analysis behaviour

| Flag | Description |
|---|---|
| `-c`, `--config <FILE>` | Path to config. Default: `rustqual.toml` in the target directory. |
| `--coverage <FILE>` | Path to a coverage report: `llvm-cov`'s JSON export (`cargo llvm-cov --json`). LCOV is not read: a run handed one stops with exit code 2; a missing report is a warning, and the analysis does without it ([why and how to switch](./test-quality.md#from-lcov)). Enables TQ-004 / TQ-005. |
| `--stamp-index` | Write `<INDEX>.stamp` beside each index (`--scip` or `scip_index`): hashes of the index, of the documents it lists and of the settings cargo reads to build its workspace. While they hold, the index is used whatever the file dates say; once one differs, it is not, whatever they say. A stamp of another index or anything else at its place keeps the index from use: stamp again after every indexing. Needs `cargo metadata` and a `Cargo.lock`; refuses an index older than the code or made from other code. See [code-reuse.md](./code-reuse.md#items-of-the-same-name). |
| `--scip <INDEX>` | Path to a SCIP index, as `ridx scip . --output index.scip` or `rust-analyzer scip . --output index.scip` writes it. Tells items of the same name apart for DRY-002, DRY-006, DRY-007 and stale markers. Repeatable, with an index for each target or feature set. See [code-reuse.md](./code-reuse.md#items-of-the-same-name). |
| `--cargo-metadata <MODE>` | Where the crate targets come from: `auto` (default), `required` or `off`; overrides `cargo_metadata` in the config. See [Crate targets](#crate-targets). |
| `--explain <FILE>` | Diagnostic mode: explain architecture-rule classification for one file. |
| `--watch` | Watch for file changes and re-analyse continuously. |

## Strictness toggles

| Flag | Description |
|---|---|
| `--strict-closures` | Treat closures as logic (stricter IOSP). |
| `--strict-iterators` | Treat iterator chains (`.map`, `.filter`, …) as logic. |
| `--strict-error-propagation` | Count `?` as logic (implicit control flow). |
| `--allow-recursion` | Allow recursive calls — don't count as violations. |

## Exit-code controls

| Flag | Description |
|---|---|
| `--no-fail` | Don't exit `1` on findings. Useful for local exploration. |
| `--fail-on-warnings` | Treat warnings (suppression-ratio overrun, a SCIP index that is not used) as errors. |
| `--min-quality-score <N>` | Minimum overall quality score (0–100). Exit `1` if below. |
| `--fail-on-regression` | Used with `--compare`. Exit `1` only when quality regresses vs baseline. |

## Baseline / regression

| Flag | Description |
|---|---|
| `--save-baseline <FILE>` | Save current results as baseline JSON. |
| `--compare <FILE>` | Compare current results against a saved baseline. |

Typical workflow:

```bash
rustqual --save-baseline baseline.json
git add baseline.json && git commit -m "Add quality baseline"

# In CI:
rustqual --compare baseline.json --fail-on-regression
```

## Sorting

| Flag | Description |
|---|---|
| `--sort-by-effort` | Sort IOSP violations by refactoring effort (highest first). |

## Project setup

| Flag | Description |
|---|---|
| `--init` | Generate a `rustqual.toml` calibrated to your current codebase metrics. |
| `--completions <SHELL>` | Emit shell completions. Supported: `bash`, `zsh`, `fish`, `elvish`, `powershell`. |

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success — no findings, or `--no-fail` set. |
| `1` | Findings; or regression vs baseline; or score below `--min-quality-score`; or warnings present (`--fail-on-warnings`). |
| `2` | Configuration error — invalid or unreadable `rustqual.toml`. |

## Common compositions

```bash
# Local exploration
rustqual --no-fail --verbose

# CI hard gate with coverage and PR annotations
rustqual --coverage coverage.json --min-quality-score 90 --fail-on-warnings --format github

# Baseline-based regression gate
rustqual --compare baseline.json --fail-on-regression --format github

# Explain why a file is failing the architecture dimension
rustqual --explain src/foo/bar.rs
```

## Related

- [reference-configuration.md](./reference-configuration.md) — every config option in `rustqual.toml`
- [reference-output-formats.md](./reference-output-formats.md) — every `--format` value with examples
- [ci-integration.md](./ci-integration.md) — putting flags together in CI
