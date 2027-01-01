//! The `#[allow(dead_code)]` in force at a declaration.
//!
//! Rust lint levels are inherited: `#![allow(dead_code)]` at the top of a file
//! covers everything in it, and the attribute on a module covers everything the
//! module declares — the generated-code idiom is one attribute on the `mod`,
//! not one per item. Reading only a declaration's own attributes therefore
//! reports items the author has already excused, and contradicts what both
//! dead-code checks document.
//!
//! DRY-002 (functions) and DRY-006 (types) each collect declarations with their
//! own visitor, so the inherited context lives here rather than in either.

use super::dead_code_level;
use crate::adapters::shared::cfg_test::{applied_metas, is_test_scope};

/// The `dead_code` lint level in force. Rust resolves levels innermost-first,
/// so an inner `deny` really does revoke an outer `allow` — modelling the
/// context as a one-way flag would keep suppressing what the author re-armed.
/// Only `allow` excuses a declaration; `warn` and `deny` both mean "report it",
/// which is what rustqual does anyway. `forbid` is `Report` that a narrower
/// scope may not relax: for rustc an inner `allow` under it is an error, so
/// honouring one would silence something the compiler never would.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeadCodeLevel {
    Allow,
    Report,
    Forbid,
}

impl DeadCodeLevel {
    /// How strict a level is, for the stricter of two.
    /// Operation: match.
    fn strictness(self) -> u8 {
        match self {
            Self::Allow => 0,
            Self::Report => 1,
            Self::Forbid => 2,
        }
    }
}

/// The level in each build: with `test` and without. A `cfg_attr` may set
/// it in one of them only.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Levels {
    with_test: DeadCodeLevel,
    without_test: DeadCodeLevel,
}

impl Levels {
    /// Reported in both builds: what nothing excuses.
    pub(crate) const REPORT: Self = Self {
        with_test: DeadCodeLevel::Report,
        without_test: DeadCodeLevel::Report,
    };

    /// Whether a declaration in test code (in the test build alone) or in
    /// production code (in both) is excused: allowed in every build it is in.
    /// Operation: comparisons.
    fn allow(self, in_test: bool) -> bool {
        let allowed = |level| level == DeadCodeLevel::Allow;
        allowed(self.with_test) && (in_test || allowed(self.without_test))
    }

    /// The stricter of two in each build: what a file mounted twice keeps,
    /// as rustc reports in the module that does not allow.
    /// Operation: comparisons.
    pub(crate) fn stricter(self, other: Self) -> Self {
        let pick = |a: DeadCodeLevel, b: DeadCodeLevel| match a.strictness() >= b.strictness() {
            true => a,
            false => b,
        };
        Self {
            with_test: pick(self.with_test, other.with_test),
            without_test: pick(self.without_test, other.without_test),
        }
    }
}

/// A walk that declares things: whether it stands in test code, and the
/// lint level in force, both set by the attributes of what it enters.
pub(crate) trait DeclarationScope: Sized {
    /// Its test flag and its lint level.
    fn scope(&mut self) -> (&mut bool, &mut AllowScope);

    /// Walk what `attrs` stand on as test code if only a test build has it,
    /// under the lint level they set.
    /// Operation: context swap around the walk.
    fn scoped(&mut self, attrs: &[syn::Attribute], is_fn: bool, walk: impl FnOnce(&mut Self)) {
        let (in_test, allow) = self.scope();
        let previous = (*in_test, allow.enter(attrs));
        *in_test |= is_test_scope(attrs, is_fn);
        walk(self);
        let (in_test, allow) = self.scope();
        *in_test = previous.0;
        allow.leave(previous.1);
    }
}

/// The level in force, tracked down the lexical scopes.
pub(crate) struct AllowScope {
    inherited: Levels,
}

impl Default for AllowScope {
    fn default() -> Self {
        Self {
            inherited: Levels::REPORT,
        }
    }
}

impl AllowScope {
    /// Start with the level this file inherits from the module that declares
    /// it — see `inherited_allow`. `Report` for a file no module chain reaches.
    /// Operation: struct construction, no own calls.
    pub(crate) fn with_baseline(inherited: Levels) -> Self {
        Self { inherited }
    }

    /// Start a file: its inner attributes (`#![allow(dead_code)]`) apply to
    /// everything below, over whatever it inherited — a file's own `#[deny]`
    /// revokes an `#[allow]` on the module that declares it, exactly as it
    /// would one item up in the same file.
    /// Trivial: delegates to `effective`.
    pub(crate) fn enter_file(&mut self, attrs: &[syn::Attribute]) {
        self.inherited = self.effective(attrs);
    }

    /// Enter a scope-forming item, returning the level to restore afterwards.
    /// An explicit level on the item wins over the inherited one.
    /// Trivial: delegates to `effective`.
    pub(crate) fn enter(&mut self, attrs: &[syn::Attribute]) -> Levels {
        let previous = self.inherited;
        self.inherited = self.effective(attrs);
        previous
    }

    /// Operation: level restore, no own calls.
    pub(crate) fn leave(&mut self, previous: Levels) {
        self.inherited = previous;
    }

    /// Whether a declaration carrying `attrs`, in test code or not, is
    /// excused — by its own lint level, by the one it inherits, in every
    /// build it is in, or by being an export.
    /// Operation: two conditions, own calls in the operands.
    pub(crate) fn covers(&self, attrs: &[syn::Attribute], in_test: bool) -> bool {
        self.effective(attrs).allow(in_test) || is_export_root(attrs)
    }

    /// The level in force for a declaration carrying `attrs`.
    /// Trivial: delegates to the free form.
    fn effective(&self, attrs: &[syn::Attribute]) -> Levels {
        level_under(self.inherited, attrs)
    }
}

/// Whether these attributes make the item reachable from outside the compiled
/// artefact, which rustc's own `dead_code` lint treats as a live root.
///
/// `#[no_mangle]`, `#[used]` and `#[export_name = "…"]` are how an FFI or
/// plugin boundary is spelled: the caller is a linker, not any line of Rust in
/// the workspace, so "nothing refers to it" is the normal state and reporting
/// it is a false finding. Since reachability, the mistake no longer costs one
/// line but everything the export names.
///
/// The compiler and the test harness call in from outside just the same:
/// `#[proc_macro]`, `#[panic_handler]`, `#[bench]`, `#[divan::bench]`. So does
/// what a framework's macro registers, see `FRAMEWORK_ATTRS`.
///
/// Rust 2024 requires the `#[unsafe(no_mangle)]` spelling, so both forms are
/// read — a check that knew only the bare one would expire at the next edition
/// bump. Behind a `cfg_attr` they count too, unless only a test build gets them.
/// Operation: attribute scan, own calls in the closure.
pub(crate) fn is_export_root(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().flat_map(applied_metas).any(|(meta, in_test)| {
        let path = meta.path();
        let name = path.segments.last().map(|segment| &segment.ident);
        let mut listed = EXPORT_ATTRS.iter().chain(&FRAMEWORK_ATTRS);
        let exports = name.is_some_and(|name| listed.any(|n| name == n))
            || (path.is_ident("unsafe") && wraps_export(&meta));
        exports && !in_test
    })
}

/// The attribute names that make an item a root for the linker, the compiler or
/// the test harness.
const EXPORT_ATTRS: [&str; 10] = [
    "no_mangle",
    "used",
    "export_name",
    "proc_macro",
    "proc_macro_derive",
    "proc_macro_attribute",
    "panic_handler",
    "alloc_error_handler",
    "global_allocator",
    "bench",
];

/// The attributes whose macro writes the call from outside, on a function or on
/// the `impl` block of its methods. Not in here: what is registered by name
/// (`#[tauri::command]`, `#[get("/")]`), since a name left out is a finding.
const FRAMEWORK_ATTRS: [&str; 32] = [
    // Other languages
    "wasm_bindgen",
    "pyfunction",
    "pymethods",
    "pymodule",
    "pymodule_init",
    "napi",
    "nif",
    "export", // uniffi
    "godot_api",
    "pg_extern",
    // GraphQL, OpenAPI, D-Bus, smart contracts, tools of a model
    "Object",
    "ComplexObject",
    "Subscription",
    "graphql_object",
    "OpenApi",
    "interface",
    "dbus_interface",
    "contract",
    "contractimpl",
    "near_bindgen",
    "entry_point",
    "tool",
    "prompt",
    // The hardware, the loader, the linker, a verifier
    "entry",
    "pre_init",
    "exception",
    "interrupt",
    "ctor",
    "dtor",
    "distributed_slice",
    "proof",
    "proof_for_contract",
];

/// Whether an `#[unsafe(…)]` wrapper carries one of them.
/// Operation: token scan, own call in the closure.
fn wraps_export(meta: &syn::Meta) -> bool {
    let syn::Meta::List(list) = meta else {
        return false;
    };
    crate::adapters::shared::macro_tokens::all_idents(&list.tokens)
        .any(|ident| EXPORT_ATTRS.contains(&ident.as_str()))
}

/// The level `attrs` set under an `inherited` one: their own, unless the
/// surrounding scope forbids, which nothing narrower may relax.
///
/// Free rather than a method because the same rule applies one level up, where
/// there is no scope object yet — `inherited_allow` combines a parent module's
/// level with a `mod` declaration's attributes before any file is walked.
/// Operation: inherited-level dispatch, own call in the arm.
pub(crate) fn level_under(inherited: Levels, attrs: &[syn::Attribute]) -> Levels {
    let under = |inherited: DeadCodeLevel, test: bool| match inherited {
        DeadCodeLevel::Forbid => DeadCodeLevel::Forbid,
        inherited => dead_code_level(attrs, test).unwrap_or(inherited),
    };
    Levels {
        with_test: under(inherited.with_test, true),
        without_test: under(inherited.without_test, false),
    }
}
