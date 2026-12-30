# Reference: output formats

`--format <FMT>` switches the output format. All formats except `dot` render the same underlying findings + summary — they differ only in serialisation. **`dot` is data-only**: it ignores findings and orphan suppressions and renders the per-function call graph. A run can therefore exit non-zero on architecture findings or `ORPHAN-001` while the DOT artifact carries no diagnostic; pair `--format dot` with a second run in `text` / `sarif` / `json` for the diagnostic surface.

| Format | Use case |
|---|---|
| `text` (default) | Local exploration, terminal use. Coloured summary. |
| `json` | Machine-readable, full detail. Pipe to `jq`, custom dashboards. |
| `github` | `::error::` / `::warning::` annotations on the GitHub PR diff. |
| `sarif` | GitHub Code Scanning, Azure DevOps, any SARIF v2.1.0 consumer. |
| `dot` | Graphviz per-function IOSP call graph (coloured by classification). |
| `html` | Self-contained HTML report. Publishable as CI artifact. |
| `ai`, `ai-json` | Compact representations tuned for LLM agents. |

`--json` is shorthand for `--format json`.

## `text` (default)

```
── src/order.rs
  ✓ INTEGRATION process_order (line 12)
  ✓ OPERATION   calculate_discount (line 28)
  ✗ VIOLATION   process_payment (line 48) [MEDIUM]

═══ Summary ═══
  Functions: 24    Quality Score: 82.3%

  IOSP:           85.7%
  Complexity:     90.0%
  DRY:            95.0%
  SRP:           100.0%
  Test Quality:  100.0%
  Coupling:      100.0%
  Architecture:  100.0%

4 quality findings. Run with --verbose for details.
```

`--verbose` adds every function and file with what it measures against its limit:

```
── src/order.rs 212/300 lines
  ✓ OPERATION   calculate_discount (line 28)  lines 14/60, cognitive 3/15, cyclomatic 4/10, nesting 2/4, params 2/5
```

A value without a limit (a trait method's parameters, a switched-off check) stands
alone. `--findings` collapses to one finding per line for piping, and shows no values.
Each line starts with `file:line:column` where the finding has a column (the
function's name, an import's `use`, a fragment's first statement), as rustc
writes it, so two functions of one name on one line stay two lines.

## Measured values, in every format

Every format but `github` and `--findings` shows, for each function, its length,
cognitive and cyclomatic complexity, nesting and parameter count, each with the limit
it is measured against, and for each file its production lines with the file length
limit. So a function at 58 of 60 lines can be seen before it becomes a finding. The
limit is the one the check uses: a test function is measured against
`[tests].max_function_lines`, a trait method has no parameter limit (its signature is
the trait's). A switched-off check gives none, so its value stands alone; with
`[srp] enabled = false` no file length is measured at all. The `ai` and `sarif`
function rows carry `iosp_allowed`, as `json` carries `suppressed`: a violation
`qual:allow(iosp)` excuses keeps its class. `github` shows only the
findings and the nearly-full notes below, `--findings` only the findings.

A file at `[srp].nearly_full` of its length limit or more (0.9 by default), but not over
it, is **nearly full**: a note that new code belongs in a file of its own. It is no
finding and does not fail a run. `json` and the `ai` and `sarif` file rows carry
`nearly_full`, `html` and `dot` mark the file, the text lists it under "Notes" (and on the
file's line with `--verbose`), and `github` writes a `::notice`. `--findings` leaves it
out.

## `json`

Full structured output. Each finding type has its own dimension-specific
section so consumers can pivot per dimension instead of filtering one
flat array. Top-level keys:

```jsonc
{
  "summary": {
    "total": 24, "integrations": 12, "operations": 8, "violations": 2, "trivial": 2,
    "iosp_score": 0.91, "quality_score": 0.823,
    "dimension_scores": [0.91, 0.95, 0.88, 1.0, 1.0, 1.0, 1.0],
    "complexity_warnings": 1, "duplicate_groups": 1, "dead_code_warnings": 1,
    "tq_no_assertion_warnings": 1, "architecture_warnings": 0,
    "orphan_suppressions": 0, "all_suppressions": 3,
    "suppression_ratio_exceeded": false,
    "index_not_used": false
    /* ... per-dimension counters ... */
  },
  "functions": [
    { "name": "process_payment", "qualified_name": "process_payment",
      "file": "src/order.rs", "line": 48, "column": 8,
      "parent_type": null, "classification": "violation",
      "severity": "medium", "suppressed": false,
      "logic": [{ "kind": "if", "line": "50" }],
      "calls": [{ "name": "log", "line": "53" }],
      "parameter_count": 2, "is_trait_impl": false,
      "complexity": { "cognitive_complexity": 16, "cyclomatic_complexity": 9,
                      "max_nesting": 3, "function_lines": 41 /* … */ },
      "limits": { "function_lines": 60, "cognitive_complexity": 15,
                  "cyclomatic_complexity": 10, "max_nesting": 4,
                  "parameter_count": 5 } }
  ],
  "files": [
    { "file": "src/order.rs", "production_lines": 212, "length_limit": 300 }
  ],
  "complexity_findings": [
    { "file": "src/order.rs", "line": 48,
      "message": "cognitive complexity 16 in process_payment",
      "function": "process_payment", "function_line": 48, "function_column": 8,
      "kind": "cognitive_complexity", "value": 16, "max": 15 }
  ],
  "coupling": {
    "modules": [
      { "name": "order", "afferent": 1, "efferent": 7, "instability": 0.875,
        "breaches": [{ "limit": "instability", "value": 0.875, "max": 0.8 },
                     { "limit": "fan_out", "value": 7.0, "max": 6.0 }] }
    ],
    "cycles": [], "sdp_violations": []
  },
  "duplicates": [/* … */],
  "dead_code":  [/* … */],
  "fragments":  [/* … */],
  "boilerplate": [/* … */],
  "wildcard_warnings": [/* … */],
  "tq_warnings": [/* … */],
  "structural_warnings": [/* … */],
  "repeated_matches": [/* … */],
  "srp": { "struct_warnings": [/* … */], "module_warnings": [/* … */],
           "param_warnings": [/* … */], "name_warnings": [/* … */] },
  "architecture_findings": [
    { "rule_id": "architecture/call_parity/no_delegation",
      "severity": "medium", "file": "src/cli/handlers.rs", "line": 17,
      "message": "cli pub fn delegates to no application function",
      "suppressed": false }
  ],
  "orphan_suppressions": [/* … */]
}
```

A wildcard import in a function's body names that function (`function`,
`function_line`, `function_column` in `wildcard_warnings`).

A function is identified by where its name stands: `line` and `column` (both
1-based) of the `fn`'s name. Two functions can share a line, never that place.
Every finding about a function names it the same way, with the inline modules
and the type around it (`cache::Cache<K>::get`: the entry's `qualified_name`),
in this format and in every other. An entry that names a function gives the
place of its name too: `line` and `column` where the entry stands at the
function, `function_line` and `function_column` where it stands in its body
(a fragment, a repeated match). The exception is functions a macro writes, which can share a
place: there a finding keeps the name its own check gives.

Use this for custom dashboards, regression tracking, or piping into shell tooling:

```bash
rustqual --format json | jq '.summary.quality_score'
rustqual --format json | jq '.architecture_findings[] | select(.severity == "high")'
```

## `github`

GitHub Actions workflow-command annotations. Inline on the PR diff:

```
::error file=src/order.rs,line=48,col=8::IOSP violation: logic=[if (line 50)], calls=[helper (line 53)]
::warning file=src/utils/legacy.rs,line=12::Dead code detected: legacy::unused
::warning file=src/payment.rs,line=88::Stale qual:allow(complexity, max_cyclomatic=20) marker — no finding in window.
```

The annotation format is `::{level} file=<path>,line=<n>[,col=<n>]::{message}`,
with the 1-based column where the finding has one —
GitHub does not show a structured rule-code title for these formats,
so the rule context is folded into the message text. The trailing
summary annotation (`::error::Quality analysis: N finding(s)…` or
`::notice::Quality score: …`) reflects the **default-fail** outcome
of the run. For per-rule filtering in CI, use `--format sarif` and
upload to Code Scanning instead.

## `sarif`

SARIF v2.1.0. Designed for GitHub Code Scanning, but consumed by Azure DevOps, Sonatype, and any SARIF tool.

```yaml
- run: rustqual --format sarif > rustqual.sarif
- uses: github/codeql-action/upload-sarif@v4
  with:
    sarif_file: rustqual.sarif
```

Findings show up in the **Security** tab as Code Scanning alerts. Each rule has a stable rule ID (`CX-001`, `DRY-002`, etc.) so dismissals persist across runs.

A result that stands at a function's name carries its `startColumn` (1-based), and the run declares `columnKind: unicodeCodePoints`, since rustqual counts columns in characters.

The measured values stand in the run's `properties` bag, as `functions` and `files` in the
rows `ai-json` uses; a consumer that reads only `results` is not affected.

## `dot`

Per-function IOSP call graph in Graphviz format. Nodes are functions
(coloured by classification: integrations green, operations blue,
violations red, trivial grey), each labelled with what it measures
against its limits; the functions of a file stand in a cluster labelled
with the file's length; a file without functions gets a "no functions"
node, since Graphviz draws no empty cluster. A function whose IOSP
violation is excused is drawn too, marked "iosp allowed". Edges follow
`own_calls` from each function's body, resolved as IOSP's leaf
reclassification and `qual:recursive` resolve them: a call through a path
reaches what the module it names declares (`crate::m::f()`, `super::f()`,
an import or alias of the path), `Self::f` the caller's own `impl`, and a
call into a generic `impl` (`G::<u16>::mk()`) every `impl` of `G`, since
the arguments as written prove no type; `<S as T>::f()` reaches the `f` of
every `impl` of a trait named `T` for a type `S`, in any module (by the name
written or the name the imports give it, at the call and at the `impl`), and
the default `f` of a trait `T` (which one is the compiler's choice), provided
one such `impl` reads the trait through its imports as the call does; with no
such `impl` of `f`, the default only where the type has an `impl` of `T`
written out without `f` (`impl T for S {}`), and otherwise nothing: the
`impl` meant is out of sight (a derive, a macro's `impl`, a blanket `impl`),
as for a trait of `std`; `S::f()` the inherent one
where `S` has both in one module. A recursion `qual:recursive` takes out
draws no edge, while another call of the same name keeps its own. A function
declared in a body is called from that body alone. Where a call cannot
be placed (a method call `x.f()`, which records only the name and
reaches only functions that take `self`, or a re-export), it reaches the
functions of that name of the caller's own `impl`, then its type, in the
caller's module first, then anywhere, and of those the ones in the
caller's file. A call to nothing the graph
knows draws no edge.

```bash
rustqual --format dot | dot -Tpng -o callgraph.png
rustqual --format dot | dot -Tsvg -o callgraph.svg
```

Useful for spotting integrations that orchestrate too much, violations
clustered around a hub, or trivial leaves that could be inlined. For
module-level dependency cycles use the `coupling` section in the text
or HTML report instead.

## `html`

Self-contained HTML report — no external CSS/JS, no network required. Embed in CI as an artifact:

```yaml
- run: rustqual --format html > quality.html
- uses: actions/upload-artifact@v7
  with:
    name: quality-report
    path: quality.html
```

The HTML report includes:

- Per-dimension score cards (one per dimension) at the top.
- Collapsible `<details>` sections per dimension with the full
  finding tables (IOSP, Complexity, DRY, SRP, Coupling, Test Quality,
  Architecture).
- A "Measured values" section: every function and file with what it measures against its limit.
- Per-module coupling table (afferent / efferent / instability, and each limit the module exceeds).
- Orphan-suppression table when stale or too-loose `qual:allow` markers exist (with a Status column).

The artifact is fully self-contained — no external CSS, no scripts,
no sortable/filterable interactions. Open it in a browser or embed
it as a CI artifact and read top-to-bottom.

## `ai` / `ai-json`

Compact representations tuned for LLM consumption: what `json` shows,
in fewer tokens. Besides the findings they carry the `summary` as `json`
writes it, a `functions` table (each function's values with their limits,
`lines`/`lines_max` and so on), a `files` table and a `modules` table
(coupling). In `ai` each table is one header line and one line per row.

- `ai` — TOON-encoded version of the same envelope as `ai-json`.
  Token-efficient indented form for prompt embedding.
- `ai-json` — compact (single-line) JSON envelope. Same content as
  the TOON form, just JSON-encoded; both prioritise token efficiency
  for LLM prompts. Example expanded for readability:

  ```jsonc
  {
    "version": "1.2.2",
    "findings": 2,
    "findings_by_file": {
      "src/order.rs": [
        { "category": "violation", "line": 48, "column": 8,
          "fn": "order::process_payment",
          "detail": "logic + calls (logic lines 50, call lines 53)" }
      ],
      "<workspace>": [
        { "category": "cycle", "line": 0, "column": null, "fn": "",
          "detail": "a -> b -> a" }
      ]
    }
  }
  ```

  The grouping key is the file path (`<workspace>` for findings
  without a file location). Each entry has `category` (a stable
  per-dim slug like `violation`, `cognitive_complexity`, `cycle`,
  `architecture`, `orphan_suppression`), `line`, `column` (1-based, `null`
  where the finding has none), `fn` (qualified
  function name such as `Cache<K>::get`, the same in every format; empty for a
  finding about no function, such as a struct, a module or a cycle), and `detail`
  (one-line description of the finding). Same content as `ai`,
  different encoding.

  If `--scip` names an index that does not fit the code, the envelope
  also has `"index_not_used": true`. `json` has it in the summary,
  `sarif` as a notification of the run, `github` as a `::warning::`,
  and `html` beside the counts.

Unread fields (`DRY-007`) stand in `dead_types` with `"item": "field"` in `json`,
and have the category `unread_field` in the `ai` formats.

Useful when you're piping rustqual output into a coding agent
(Claude Code, Cursor, etc.). Since the tables hold a row for every function
and file, the output grows with the project: about 780 KB for rustqual's own
6,000 functions, a sixth of `json`. To hand over the findings alone, use
`--findings`:

```bash
rustqual --findings | claude code "Fix these findings"
```

## Choosing a format

| Audience | Format |
|---|---|
| Developer at a terminal | `text` |
| GitHub PR reviewer | `github` |
| GitHub Code Scanning | `sarif` |
| Custom CI dashboard | `json` |
| Architecture review meeting | `dot` (rendered to PNG/SVG) |
| Stakeholder report | `html` artifact |
| LLM agent prompt | `ai` / `ai-json` |

Most CI configurations use `github` or `sarif` (or both). Local development: `text`. Tooling integration: `json`.

## Related

- [reference-cli.md](./reference-cli.md) — `--format` and other flags
- [ci-integration.md](./ci-integration.md) — CI examples for each format
- [reference-rules.md](./reference-rules.md) — catalog of stable rule codes and where each surface emits them
