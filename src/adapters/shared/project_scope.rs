use std::collections::{HashMap, HashSet};

use syn::visit::Visit;
use syn::{File, ImplItem, TraitItem};

use super::trivial_accessors::{has_trivial_self_signature, is_trivial_accessor_body};

/// Collects all declared function/method/type names across a project.
///
/// Used in a two-pass analysis: first pass builds the scope, second pass
/// uses it to distinguish own calls from external ones.
#[derive(Debug, Clone, Default)]
pub struct ProjectScope {
    /// Free functions: `classify_function`, `collect_rust_files`, …
    pub functions: HashSet<String>,
    /// Methods from impl/trait blocks: `analyze_file`, `load`, …
    pub methods: HashSet<String>,
    /// The declared types and every type an `impl` is for (`Vec` of `impl Ext for Vec<u8>`).
    pub types: HashSet<String>,
    /// The workspace's own types: those it declares (struct, enum, union,
    /// trait) and those it writes an inherent `impl` for, which Rust allows
    /// for a local type only (one a macro declares, an alias). A type it only
    /// implements a trait for is none: `Vec::new()` is no own call beside
    /// `impl Ext for Vec<u8>`.
    pub own_types: HashSet<String>,
    /// Module names, inline or in a file of their own: what a path can
    /// start from inside the workspace (`m::g()`, `m::A::g()`).
    pub modules: HashSet<String>,
    /// Methods that take `self`, in an `impl` or a trait: only these can be
    /// called as `x.method()`.
    pub takes_self: HashSet<String>,
    /// Trivial getters: single-receiver, single-statement methods (equivalent to field access).
    pub trivial_methods: HashSet<String>,
    /// Methods that only appear in trait contexts (trait defs or trait impls), never in inherent impls.
    /// Dot-syntax calls to these are polymorphic dispatch, not own calls.
    pub trait_only_methods: HashSet<String>,
    /// The methods taking `self` by bare type name, each with the
    /// specialisation of the `impl` that gives it: what `self.m()` can reach.
    pub self_methods: HashMap<String, Vec<(String, Specialisation)>>,
}

/// Which values of a generic type an `impl` is for, by its type and const
/// arguments (lifetimes tell no specialisations apart).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Specialisation {
    /// Every value: no arguments, or only the impl's own parameters
    /// (`impl<T> G<T>`).
    Every,
    /// Only these arguments, spelled as `extract_type_name` spells them
    /// (`impl G<u8>` → `"u8"`).
    Only(String),
}

impl ProjectScope {
    /// Build a ProjectScope from a set of already-parsed files.
    pub fn from_files(files: &[(&str, &File)]) -> Self {
        let mut collector = ScopeCollector {
            functions: HashSet::new(),
            methods: HashSet::new(),
            types: HashSet::new(),
            own_types: HashSet::new(),
            modules: HashSet::new(),
            takes_self: HashSet::new(),
            trivial_candidates: HashSet::new(),
            non_trivial_methods: HashSet::new(),
            trait_method_names: HashSet::new(),
            concrete_method_names: HashSet::new(),
            self_methods: HashMap::new(),
        };
        files
            .iter()
            .for_each(|(_, file)| collector.visit_file(file));
        ProjectScope {
            functions: collector.functions,
            methods: collector.methods,
            types: collector.types,
            own_types: collector.own_types,
            modules: collector.modules,
            takes_self: collector.takes_self,
            trivial_methods: collector
                .trivial_candidates
                .difference(&collector.non_trivial_methods)
                .cloned()
                .collect(),
            trait_only_methods: collector
                .trait_method_names
                .difference(&collector.concrete_method_names)
                .cloned()
                .collect(),
            self_methods: collector.self_methods,
        }
    }

    /// Is `name` an own *function* call (path-style: `func()`, `Type::func()`,
    /// `m::func()`, `crate::m::Type::func()`)? Only what names a function the
    /// workspace writes:
    ///
    /// - Single segment (`classify_function`): checks `functions`
    /// - `Self::method`: checks `methods` excluding trait-only
    /// - `Type::func`: an associated function of an own type (`own_types`)
    ///   that the workspace writes (not a derive's `default`) and that is no
    ///   trait-only method, alone or behind a path from the workspace
    /// - `m::func`: a free function, behind modules of the workspace only
    ///   (`crate`/`self`/`super` or a declared module). A path through `std`,
    ///   `core` or `alloc` is none, whatever the workspace calls a module.
    ///
    /// Operation: segment matching, no own calls.
    pub fn is_own_function(&self, name: &str) -> bool {
        let segments: Vec<&str> = name.split("::").collect();
        // A function the workspace writes, not one a derive does (`default`),
        // nor a variant built (`Event::Release(x)` beside a `fn Release`).
        let associated = |method: &str| {
            let written = self.methods.contains(method);
            !method.starts_with(char::is_uppercase)
                && written
                && !self.trait_only_methods.contains(method)
        };
        let module = |segment: &&str| {
            matches!(*segment, "crate" | "self" | "super") || self.modules.contains(*segment)
        };
        let from_workspace = |front: &[&str]| {
            let root = front.first().copied().unwrap_or_default();
            !matches!(root, "std" | "core" | "alloc") && front.iter().all(module)
        };
        let of_own_type = |front: &[&str], owner: &str, method: &str| {
            self.own_types.contains(owner) && from_workspace(front) && associated(method)
        };
        match segments.as_slice() {
            [single] => self.functions.contains(*single),
            ["Self", method] => {
                self.methods.contains(*method) && !self.trait_only_methods.contains(*method)
            }
            // A type and a module may share a name (`struct m` somewhere,
            // `mod m` here): either reading makes the call the workspace's.
            [front @ .., owner, method] if of_own_type(front, owner, method) => true,
            [front @ .., function] => from_workspace(front) && self.functions.contains(*function),
            [] => false,
        }
    }

    /// Is `name` an own *method* call (dot-style: `.method()`)?
    /// Fallback for receivers with unknown type.
    /// Operation: boolean logic, no own calls.
    pub fn is_own_method(&self, name: &str) -> bool {
        self.methods.contains(name)
            && self.takes_self.contains(name)
            && !self.trivial_methods.contains(name)
            && !self.trait_only_methods.contains(name)
    }

    /// Is `.method()` an own call when called on `self` inside an impl of `parent_type`?
    /// Layer 1: checks if this specific type defines the method, taking
    /// `self`. The methods are kept under the type's bare name, so `G<T>` is
    /// asked as `G`, and then only an `impl` for every `G` or for these very
    /// arguments counts: `self.len()` in `G<String>` does not reach a `len`
    /// only `impl G<u8>` gives.
    /// Operation: lookup logic.
    pub fn is_own_self_method(&self, method: &str, parent_type: &str) -> bool {
        let type_name = parent_type.split('<').next().unwrap_or(parent_type).trim();
        let wanted = caller_arguments(parent_type);
        let reaches = |spec: &Specialisation| match (spec, &wanted) {
            (Specialisation::Every, _) | (_, None) => true,
            (Specialisation::Only(given), Some(wanted)) => given == wanted,
        };
        self.self_methods
            .get(type_name)
            .is_some_and(|ms| ms.iter().any(|(m, spec)| m == method && reaches(spec)))
            && !self.trivial_methods.contains(method)
            && !self.trait_only_methods.contains(method)
    }
}

/// The type and const arguments of a path segment, each spelled by `quote`,
/// lifetimes left out.
/// Operation: filtering and spelling.
fn type_arguments(args: &syn::PathArguments) -> Vec<String> {
    match args {
        syn::PathArguments::AngleBracketed(a) => a
            .args
            .iter()
            .filter(|arg| !matches!(arg, syn::GenericArgument::Lifetime(_)))
            .map(|arg| quote::quote!(#arg).to_string())
            .collect(),
        _ => Vec::new(),
    }
}

/// The arguments the type of an `impl` is written with, `None` without any:
/// `"G<'a,String>"` → `"String"`.
/// Integration: parse, then spell.
fn caller_arguments(parent_type: &str) -> Option<String> {
    let ty: syn::TypePath = syn::parse_str(parent_type).ok()?;
    let last = ty.path.segments.last()?;
    let args = type_arguments(&last.arguments);
    (!args.is_empty()).then(|| args.join(","))
}

/// Which values an `impl` with these generics is for, by its type's
/// arguments: every one if each is one of its own parameters.
/// Operation: comparing the arguments with the parameters.
fn specialisation(args: &syn::PathArguments, generics: &syn::Generics) -> Specialisation {
    let params: HashSet<String> = generics
        .params
        .iter()
        .filter_map(|p| match p {
            syn::GenericParam::Type(t) => Some(syn::ext::IdentExt::unraw(&t.ident).to_string()),
            syn::GenericParam::Const(c) => Some(syn::ext::IdentExt::unraw(&c.ident).to_string()),
            syn::GenericParam::Lifetime(_) => None,
        })
        .collect();
    let args = type_arguments(args);
    match args.iter().all(|a| params.contains(a)) {
        true => Specialisation::Every,
        false => Specialisation::Only(args.join(",")),
    }
}

/// AST visitor that collects declarations (functions, methods, types).
struct ScopeCollector {
    functions: HashSet<String>,
    methods: HashSet<String>,
    types: HashSet<String>,
    own_types: HashSet<String>,
    modules: HashSet<String>,
    takes_self: HashSet<String>,
    trivial_candidates: HashSet<String>,
    non_trivial_methods: HashSet<String>,
    /// Methods from trait definitions and `impl Trait for Struct` blocks.
    trait_method_names: HashSet<String>,
    /// Methods from inherent (non-trait) impl blocks only.
    concrete_method_names: HashSet<String>,
    /// Methods taking `self`, by bare type, with their `impl`'s specialisation.
    self_methods: HashMap<String, Vec<(String, Specialisation)>>,
}

impl ScopeCollector {
    /// A type the workspace declares.
    /// Trivial: two inserts.
    fn declare(&mut self, name: &syn::Ident) {
        let name = syn::ext::IdentExt::unraw(name).to_string();
        self.types.insert(name.clone());
        self.own_types.insert(name);
    }

    /// Record a method of an `impl` of `owner` (its bare name and the
    /// `impl`'s specialisation, if the self type is a path).
    /// Operation: recording into the sets.
    fn record_impl_method(
        &mut self,
        method: &syn::ImplItemFn,
        owner: Option<&(String, Specialisation)>,
        is_trait_impl: bool,
    ) {
        let name = syn::ext::IdentExt::unraw(&method.sig.ident).to_string();
        self.methods.insert(name.clone());
        if method.sig.receiver().is_some() {
            self.takes_self.insert(name.clone());
        }
        if let (Some((type_name, spec)), Some(_)) = (owner, method.sig.receiver()) {
            self.self_methods
                .entry(type_name.clone())
                .or_default()
                .push((name.clone(), spec.clone()));
        }
        if is_trait_impl {
            self.trait_method_names.insert(name.clone());
        } else {
            self.concrete_method_names.insert(name.clone());
        }
        if has_trivial_self_signature(&method.sig) && is_trivial_accessor_body(&method.block) {
            self.trivial_candidates.insert(name);
        } else {
            self.non_trivial_methods.insert(name);
        }
    }
}

impl<'ast> Visit<'ast> for ScopeCollector {
    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.functions
            .insert(syn::ext::IdentExt::unraw(&node.sig.ident).to_string());
        syn::visit::visit_item_fn(self, node);
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        let owner = match &*node.self_ty {
            syn::Type::Path(tp) => tp.path.segments.last().map(|seg| {
                self.types
                    .insert(syn::ext::IdentExt::unraw(&seg.ident).to_string());
                let spec = specialisation(&seg.arguments, &node.generics);
                (syn::ext::IdentExt::unraw(&seg.ident).to_string(), spec)
            }),
            _ => None,
        };
        let is_trait_impl = node.trait_.is_some();
        // A primitive has no inherent `impl` of the workspace's; where one is
        // written, a macro attribute makes something else of it (typst).
        let primitive = |name: &str| {
            name.chars()
                .next()
                .is_some_and(|c| matches!(c, 'u' | 'i' | 'f'))
                && name[1..].parse::<u8>().is_ok()
                || matches!(name, "usize" | "isize" | "bool" | "char" | "str")
        };
        if let (Some((own, _)), false) = (&owner, is_trait_impl) {
            if !primitive(own) {
                self.own_types.insert(own.clone());
            }
        }
        for item in &node.items {
            if let ImplItem::Fn(method) = item {
                self.record_impl_method(method, owner.as_ref(), is_trait_impl);
            }
        }
        syn::visit::visit_item_impl(self, node);
    }

    fn visit_item_trait(&mut self, node: &'ast syn::ItemTrait) {
        self.declare(&node.ident);
        for item in &node.items {
            if let TraitItem::Fn(method) = item {
                let name = syn::ext::IdentExt::unraw(&method.sig.ident).to_string();
                self.methods.insert(name.clone());
                if method.sig.receiver().is_some() {
                    self.takes_self.insert(name.clone());
                }
                self.trait_method_names.insert(name);
            }
        }
        syn::visit::visit_item_trait(self, node);
    }

    fn visit_item_struct(&mut self, node: &'ast syn::ItemStruct) {
        self.declare(&node.ident);
        syn::visit::visit_item_struct(self, node);
    }

    fn visit_item_enum(&mut self, node: &'ast syn::ItemEnum) {
        self.declare(&node.ident);
        syn::visit::visit_item_enum(self, node);
    }

    fn visit_item_union(&mut self, node: &'ast syn::ItemUnion) {
        self.declare(&node.ident);
        syn::visit::visit_item_union(self, node);
    }

    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        self.modules
            .insert(syn::ext::IdentExt::unraw(&node.ident).to_string());
        // Recurse into inline modules to collect their declarations too
        syn::visit::visit_item_mod(self, node);
    }
}
