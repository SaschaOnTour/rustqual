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

use crate::adapters::shared::cfg_formula::{Formula, TEST};
use crate::adapters::shared::cfg_test::{applied_metas, is_test_code, present};
use crate::adapters::shared::lint_levels::Levels;
use crate::adapters::shared::mount_conditions::Arrival;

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
        *in_test |= is_test_code(attrs, is_fn);
        walk(self);
        let (in_test, allow) = self.scope();
        *in_test = previous.0;
        allow.leave(previous.1);
    }
}

/// The builds the walk is in and the level in force there, tracked down the
/// lexical scopes.
pub(crate) struct AllowScope {
    present: Formula,
    levels: Levels,
}

impl Default for AllowScope {
    fn default() -> Self {
        Self {
            present: Formula::True,
            levels: Levels::REPORT,
        }
    }
}

impl AllowScope {
    /// Start with the builds and the level this file arrives with from the
    /// modules that declare it — see `inherited_allow`.
    /// Operation: struct construction, no own calls.
    pub(crate) fn with_baseline(inherited: Arrival) -> Self {
        Self {
            present: inherited.present,
            levels: inherited.levels,
        }
    }

    /// Start a file: its inner attributes (`#![allow(dead_code)]`,
    /// `#![cfg(…)]`) apply to everything below, over whatever it inherited —
    /// a file's own `#[deny]` revokes an `#[allow]` on the module that
    /// declares it, exactly as it would one item up in the same file.
    /// Trivial: delegates to `enter`.
    pub(crate) fn enter_file(&mut self, attrs: &[syn::Attribute]) {
        self.enter(attrs);
    }

    /// Enter a scope-forming item, returning what to restore afterwards: its
    /// `cfg`s narrow the builds, its lint attributes set the level.
    /// Operation: two updates.
    pub(crate) fn enter(&mut self, attrs: &[syn::Attribute]) -> (Formula, Levels) {
        let present = self.present.clone().and(present(attrs));
        let levels = self.levels.under(attrs);
        (
            std::mem::replace(&mut self.present, present),
            std::mem::replace(&mut self.levels, levels),
        )
    }

    /// Operation: restore, no own calls.
    pub(crate) fn leave(&mut self, previous: (Formula, Levels)) {
        self.present = previous.0;
        self.levels = previous.1;
    }

    /// Whether a declaration carrying `attrs`, in test code or not, is
    /// excused: by its own lint level or the one it inherits, in every build
    /// it is in (test code only in builds with `test`), or by being an export.
    /// Operation: two conditions, own calls in the operands.
    pub(crate) fn covers(&self, attrs: &[syn::Attribute], in_test: bool) -> bool {
        let mut there = self.present.clone().and(present(attrs));
        if in_test {
            there = there.and(Formula::atom(TEST));
        }
        self.levels.under(attrs).excuses(&there) || is_export_root(attrs)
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
