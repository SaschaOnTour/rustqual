//! Shared test fixture for `infer_type` and friends.
//!
//! `TypeInferFixture` owns the borrowed inputs the inference engine
//! needs (workspace index, alias map, local symbols, crate roots,
//! bindings, file path, self-type). Tests mutate its public fields
//! directly — no `&mut self` helper methods, which keeps the struct
//! SRP-clean and NMS-compliant.

use crate::adapters::analyzers::architecture::call_parity_rule::local_symbols::FileScope;
use crate::adapters::analyzers::architecture::call_parity_rule::type_infer::{
    infer_type, BindingLookup, CanonicalType, InferContext, WorkspaceTypeIndex,
};
use crate::adapters::shared::use_tree::{AliasMap, ScopedAliasMap};
use std::collections::{HashMap, HashSet};

/// Parse a Rust pattern source string into `syn::Pat`. Tries `let …`
/// first (supports `x: T` annotations) and falls back to a `match` arm
/// (supports refutable patterns like `None`, `a | b`).
pub(super) fn parse_pat(src: &str) -> syn::Pat {
    if let Ok(pat) = parse_pat_as_let(src) {
        return pat;
    }
    parse_pat_as_match_arm(src)
}

fn parse_pat_as_let(src: &str) -> Result<syn::Pat, ()> {
    let wrapped = format!("fn __t() {{ let {} = _todo; }}", src);
    let file: syn::File = syn::parse_str(&wrapped).map_err(|_| ())?;
    let syn::Item::Fn(item_fn) = &file.items[0] else {
        return Err(());
    };
    let syn::Stmt::Local(local) = &item_fn.block.stmts[0] else {
        return Err(());
    };
    Ok(local.pat.clone())
}

fn parse_pat_as_match_arm(src: &str) -> syn::Pat {
    let wrapped = format!("fn __t() {{ match _x {{ {} => () }} }}", src);
    let file: syn::File = syn::parse_str(&wrapped).expect("parse wrapper");
    let syn::Item::Fn(item_fn) = &file.items[0] else {
        panic!("expected fn")
    };
    let syn::Stmt::Expr(syn::Expr::Match(m), _) = &item_fn.block.stmts[0] else {
        panic!("expected match expr")
    };
    m.arms[0].pat.clone()
}

/// Infer the type of the expression source `src` against the fixture.
pub(super) fn infer(f: &TypeInferFixture, src: &str) -> Option<CanonicalType> {
    let expr: syn::Expr = syn::parse_str(src).ok()?;
    infer_type(&expr, &f.ctx(&f.file_scope()))
}

/// Assert that `src` infers to exactly the path type `segments`.
pub(super) fn assert_infers_path<const N: usize>(
    f: &TypeInferFixture,
    src: &str,
    segments: [&str; N],
) {
    assert_eq!(
        infer(f, src),
        Some(CanonicalType::path(segments)),
        "inferred type of `{src}`"
    );
}

/// Signature shared by `extract_bindings` and `extract_for_bindings`.
type Extractor = fn(&syn::Pat, &CanonicalType, &InferContext<'_>) -> Vec<(String, CanonicalType)>;

/// Index the struct `crate::app::<owner>` with one field `field` of type
/// `crate::app::<field_ty>`, run `extract` for `pat_src` against `matched`,
/// and assert that the only binding is `field` with the indexed type.
pub(super) fn assert_binds_indexed_field(
    extract: Extractor,
    (owner, field, field_ty): (&str, &str, &str),
    pat_src: &str,
    matched: CanonicalType,
) {
    let ty = CanonicalType::path(["crate", "app", field_ty]);
    let mut f = TypeInferFixture::new();
    f.index
        .insert_struct_field(format!("crate::app::{owner}"), field, ty.clone());
    let bindings = extract(&parse_pat(pat_src), &matched, &f.ctx(&f.file_scope()));
    assert_eq!(bindings, [(field.to_string(), ty)]);
}

pub(super) struct TypeInferFixture {
    pub index: WorkspaceTypeIndex,
    pub alias_map: AliasMap,
    pub aliases_per_scope: ScopedAliasMap,
    pub local_symbols: HashSet<String>,
    pub local_decl_scopes: HashMap<String, Vec<Vec<String>>>,
    pub crate_roots: HashSet<String>,
    pub bindings: FlatBindings,
    pub file_path: String,
    pub self_type: Option<Vec<String>>,
}

impl TypeInferFixture {
    pub fn new() -> Self {
        Self {
            index: WorkspaceTypeIndex::new(),
            alias_map: AliasMap::new(),
            aliases_per_scope: ScopedAliasMap::new(),
            local_symbols: HashSet::new(),
            local_decl_scopes: HashMap::new(),
            crate_roots: HashSet::new(),
            bindings: FlatBindings::new(),
            file_path: "src/app/test.rs".to_string(),
            self_type: None,
        }
    }

    pub fn file_scope(&self) -> FileScope<'_> {
        FileScope {
            path: &self.file_path,
            alias_map: &self.alias_map,
            aliases_per_scope: &self.aliases_per_scope,
            local_symbols: &self.local_symbols,
            local_decl_scopes: &self.local_decl_scopes,
            crate_root_modules: &self.crate_roots,
            workspace_module_paths: None,
        }
    }

    pub fn ctx<'a>(&'a self, file_scope: &'a FileScope<'a>) -> InferContext<'a> {
        InferContext {
            file: file_scope,
            mod_stack: &[],
            workspace: &self.index,
            bindings: &self.bindings as &dyn BindingLookup,
            self_type: self.self_type.clone(),
            workspace_files: None,
            generic_params: None,
            reexports: None,
        }
    }
}

/// A flat `BindingLookup` for tests: name → type, no scopes. Production only
/// ever needs the scoped push/pop form, so this lives with the fixtures.
#[derive(Debug, Default)]
pub(super) struct FlatBindings {
    map: HashMap<String, CanonicalType>,
}

impl FlatBindings {
    pub(super) fn new() -> Self {
        Self::default()
    }

    /// Record a binding, replacing an existing entry for the same name.
    pub(super) fn insert(&mut self, name: &str, ty: CanonicalType) {
        self.map.insert(name.to_string(), ty);
    }
}

impl BindingLookup for FlatBindings {
    fn lookup(&self, ident: &str) -> Option<CanonicalType> {
        self.map.get(ident).cloned()
    }
}
