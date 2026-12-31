# Reference: CLI flags

```
rustqual [OPTIONS] [PATH]
```

`PATH` defaults to `.`. Run from the project root so architecture globs (`src/**`) match.

`PATH` may also be one file, as an editor hook passes it: `rustqual src/parser.rs` from the project root names the file as the run over the project does, and measures it against the same limits. What only other files can say is not known to such a run:

- Whether the file is test code: a file Cargo builds as an integration test (`tests/check.rs`) and a module made test-only by its parent (`#[cfg(test)] mod checks;` in another file) are measured as production code. Their `#[test]` functions are still tests, but helpers and the file length get the production limits, so such a run can report more than the run over the package (less only where `[tests]` sets a limit stricter than production's). The path alone cannot tell: a package may sit under a `tests/` directory, a module may be called `tests`. A `#![cfg(test)]` in the file itself is seen. To measure a test file as the package run does, run rustqual on the package.
- Calls into other files are not seen, so the dead-code checks report what only other files use, unless a `--scip` index says otherwise.
- A file named on the command line is analysed even when `exclude_files` covers it.
- Name the file from the project root, as above. Named by an absolute path or from elsewhere, its path is as typed: layer globs relative to the project do not match it, and the module a coupling row names is counted from the path's last `src/` (a file in a nested `src/` directory or under `tests/` may get another one than in the run over the project).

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
| `--stamp-index` | Write `<INDEX>.stamp` beside each index (`--scip` or `scip_index`): hashes of the index and of the files it was made from. While they hold, the index is used whatever the file dates say; once one differs, it is not, whatever they say. Refuses an index older than the code or made from other code. See [code-reuse.md](./code-reuse.md#items-of-the-same-name). |
| `--scip <INDEX>` | Path to a SCIP index, as `ridx scip . --output index.scip` or `rust-analyzer scip . --output index.scip` writes it. Tells items of the same name apart for DRY-002, DRY-006, DRY-007 and stale markers. Repeatable, with an index for each target or feature set. See [code-reuse.md](./code-reuse.md#items-of-the-same-name). |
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
