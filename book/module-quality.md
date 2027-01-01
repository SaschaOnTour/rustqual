# Use case: module-level quality

A module is the unit of cohesion. Functions inside it should belong together — same data, same purpose, same change-axis. When a module grows past a few hundred lines or starts hosting unrelated function clusters, you've usually accumulated two responsibilities pretending to be one.

rustqual checks this mechanically through SRP — Single Responsibility Principle — applied to both modules (file-level) and structs (struct-level).

## What goes wrong

- **Bloated modules** — one file accumulates 800 lines and twelve responsibilities. The new feature lands "wherever there's room" instead of in its own file.
- **God-structs** — a struct with 30 fields and 40 methods, slowly growing because nobody wants to break it apart.
- **Disconnected clusters inside one struct** — methods `a/b/c` only touch fields `x/y`, methods `d/e/f` only touch fields `z/w`. They share a name, not a responsibility. The struct should be two structs.
- **Wide signatures** — functions with 6+ parameters carrying ad-hoc context. The shape of the signature *is* the design: too many parameters means a missing struct.

## What rustqual catches

| Rule | Meaning | Default threshold |
|---|---|---|
| `SRP-001` | Struct may violate SRP — too many fields/methods or low cohesion (LCOM4 > 2) | composite score, `max_fields = 12`, `max_methods = 20` |
| `SRP-002` | Module file too long | fires above 300 production lines |
| `SRP-003` | Function has too many parameters | `max_parameters = 5` |
| `SRP-004` | Module name says nothing about its content | `topicless_names`, `split_names` |

`SRP-001` is a composite score: it weighs field count, method count, fan-out, and LCOM4 cohesion together. A struct that's slightly over on fields but cohesive elsewhere doesn't fire; one with disjoint clusters does.

## LCOM4 and responsibility clusters

LCOM4 (Lack of Cohesion of Methods, version 4) detects when a struct's methods form **disjoint groups** that share no fields. If you have:

- `Cluster A`: `methods = [authenticate, refresh_token]`, `fields = [token, expires_at]`
- `Cluster B`: `methods = [render_avatar, set_theme]`, `fields = [avatar_url, theme]`

…rustqual reports two responsibility clusters and flags the struct. The fix is usually to split into two types — one for auth, one for presentation.

The verbose output names each cluster so the refactor is mechanical:

```
✗ SRP-001  UserSession (line 12) — 2 disjoint clusters
            cluster 1: [authenticate, refresh_token] over [token, expires_at]
            cluster 2: [render_avatar, set_theme] over [avatar_url, theme]
```

## Module length

Production-line counting excludes blank lines, comments (`//` and `/* … */`, but not comment marks inside string literals), and items marked `#[cfg(test)]`. Only the marked item is excluded: production code after a `#[cfg(test)] mod tests;` or a test-only helper still counts. So a 1000-line file with 600 lines of tests counts as ~400 production lines. The threshold:

- `file_length = 300` — `SRP-002` fires when production lines exceed it (strict `>`)
- `nearly_full = 0.9` — from this share of its limit on, a file gets a "nearly full" note (no finding): new code belongs in a file of its own

Tests don't push you over the limit. Comments don't either. The number tracks production code only, which is what actually carries the maintenance cost.

## Module names

`SRP-004` reports a module named only `misc`, `helpers`, `helper`, `utils`, `util`, `common`, `stuff`, `other`, `others`, `extra` or `extras` (also numbered: `utils2`, `misc_b`), one named `part2`, `phase_1` or `part_a`, and one named by a number alone. Such a name says nothing about what the module holds, and it is usually where a too-long file was cut in two: by size, not by topic. It also gives the next piece of code no reason to go anywhere else.

- A file is named by its stem, a `mod.rs` by its directory; a trailing `_tests` is cut off first (`utils_tests` is reported, `parser_tests` is not).
- Crate roots are not judged, since Cargo names them after the binary, example, bench or test: `lib.rs`, `main.rs`, `build.rs` (wherever such a file stands, so these three words do nothing in your own lists), `src/bin/<name>.rs`, and every file directly in a package's `tests/`, `examples/` or `benches/`. Neither is the `common/mod.rs` beside them, the Rust book's place for their shared code. A `tests` module inside `src/` is judged like any other, unless no crate root is in the analysed set, as in a run over one file: then nothing tells it from a package's `tests/`, and a file directly in `tests/`, `examples/` or `benches/` is not judged. Which files are roots is what `cargo metadata` says where it answers (a `[[bin]] path` too); otherwise it is read from the paths, so run rustqual on the package or workspace directory (or on a single file by its path from there): with `src` as the analysis root, `bin/utils.rs` no longer looks like a binary.
- `topicless_names` lists the words reported alone or numbered, `split_names` those reported only with a number or a letter (`part` alone may be a topic). `rest` is not in the list, since it usually means REST. A number alone (`2.rs`, `_1.rs`) is reported whatever the lists say; `[srp] enabled = false` turns the whole dimension off.

The fix is a name for what the code does. If none fits, the module serves several topics: split it by topic, not by size. Where the name is right after all, `// qual:allow(srp, topicless_name) reason: "…"` anywhere in the file excuses it.

## Configure thresholds

```toml
[srp]
enabled = true
# max_fields = 12
# max_methods = 20
# max_fan_out = 10
# max_parameters = 5
# lcom4_threshold = 2
# file_length = 300
# topicless_names = ["misc", "helpers", "helper", "utils", "util", "common", "stuff", "other", "others", "extra", "extras"]
# split_names = ["part", "phase", "step", "half", "piece", "chunk"]
# max_independent_clusters = 2
# min_cluster_statements = 5
# smell_threshold = 0.6  # composite score for SRP-001
```

`--init` writes these defaults; it calibrates the complexity limits only, so adjust these by hand where your codebase needs it.

## Refactor patterns

**Bloated module** — split by responsibility, not by alphabetical order:

```
# Before
src/order/mod.rs            # 850 lines: validation + pricing + persistence + email

# After
src/order/mod.rs            # re-exports
src/order/validation.rs     # 180 lines
src/order/pricing.rs        # 220 lines
src/order/persistence.rs    # 190 lines
src/order/notification.rs   # 140 lines
```

**God-struct with disjoint clusters** — split into types that match the clusters:

```rust
// Before: SRP-001 with 2 clusters
struct UserSession {
    token: Token, expires_at: DateTime,
    avatar_url: String, theme: Theme,
}

// After
struct AuthSession { token: Token, expires_at: DateTime }
struct UserPresentation { avatar_url: String, theme: Theme }
```

**Parameter sprawl** — context struct or builder:

```rust
// SRP-003
fn render(width: u32, height: u32, dpi: u32, theme: Theme,
          locale: Locale, watermark: Option<&str>) { /* … */ }

// Better
fn render(opts: &RenderOptions) { /* … */ }
```

## Suppression

For modules you genuinely can't split right now (legacy entry points, autogenerated config schemas):

```rust
// qual:allow(srp, file_length=650) reason: "one well-defined responsibility;
// length comes from a 600-line lookup table that has to live together."
```

The annotation goes on the first item of the file (the topmost `pub use`, `pub fn`, struct, etc.) and applies to the file-level finding. Counts against `max_suppression_ratio`.

For struct-level suppression:

```rust
// qual:allow(srp, god_struct) reason: "public-API struct, fields are stable and intentional"
pub struct Config { /* 18 fields */ }
```

## Self-compliance

rustqual itself runs at 100% SRP and ratchets file lengths down aggressively. The CLAUDE.md note worth knowing if you adopt the same workflow:

> New report code pushes files over 300 production line SRP threshold — extract into submodules proactively.

It's cheaper to split early than to do a 5-file rewrite once the threshold trips on the next feature.

## Related

- [function-quality.md](./function-quality.md) — IOSP, complexity, SRP-003 parameter count
- [coupling-quality.md](./coupling-quality.md) — what happens between modules
- [code-reuse.md](./code-reuse.md) — duplication often signals a missing module
- [reference-rules.md](./reference-rules.md) — every rule code with details
- [reference-configuration.md](./reference-configuration.md) — every config option
