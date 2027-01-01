//! What the workspace declares and where it uses that. DRY-002, DRY-006, TQ-003
//! and the marker check all read it, and collecting it is the larger part of
//! their work, so each piece is collected once: when first asked for.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::declared_fields::DeclaredFields;
use super::field_uses::FieldUses;
use super::function_uses::collect_function_uses;
use super::function_uses::UsedFunctions;
use super::include_names::Includes;
use super::macro_reach::collect_macro_bodies;
use super::resolved::Resolved;
use super::split_names::ContextRefs;
use super::type_references::{collect_reference_graph, UsedTypes};
use super::unseen_code::writes_unseen_code;
use super::use_bindings::{collect_declared_names, DeclaredNames};
use crate::adapters::shared::cfg_test_files::unmounted_test_files;
use crate::adapters::shared::declared_field::DeclaredField;
use crate::adapters::shared::declared_function::DeclaredFunction;
use crate::adapters::shared::declared_type::DeclaredType;
use crate::adapters::shared::marked_declaration::{mark_annotated, MarkerLines};
use crate::adapters::shared::reachability::{compute_external_reach, ExternalReach};
use crate::adapters::shared::workspace::Workspace;
use crate::adapters::source::scip::ScipIndex;

/// What a marker on a type says holds for its fields, but code outside sees the
/// public ones only.
/// Operation: lookup per field, no own calls.
fn mark_with_their_type(fields: &mut [DeclaredField], types: &[DeclaredType]) {
    let by_place = types
        .iter()
        .map(|d| ((d.file.as_str(), d.line, d.column), d));
    let by_place: HashMap<(&str, usize, usize), &DeclaredType> = by_place.collect();
    for field in fields {
        let of_type = (field.file.as_str(), field.type_line, field.type_column);
        if let Some(ty) = by_place.get(&of_type) {
            field.is_api |= ty.is_api && field.is_public;
            field.is_test_helper |= ty.is_test_helper;
        }
    }
}

/// No files, for a `Usage` without test helpers.
static NO_FILES: std::sync::LazyLock<HashSet<String>> = std::sync::LazyLock::new(HashSet::new);

pub(crate) struct Usage<'a> {
    pub(crate) parsed: &'a [(String, String, syn::File)],
    /// The lines of `// qual:api`.
    pub(crate) api: &'a MarkerLines,
    /// The lines of `// qual:test_helper`.
    pub(crate) test_helper: &'a MarkerLines,
    /// The crate roots and the files of test builds.
    pub(crate) workspace: &'a Workspace,
    /// The files of `[tests].helper_paths`: their items are test helpers,
    /// what they use is used by tests.
    helper_files: &'a HashSet<String>,
    /// The files whose uses are those of tests: `cfg_test_files` and
    /// `helper_files`.
    test_context: OnceCell<HashSet<String>>,
    /// What rust-analyzer knows about the names, if the user hands that over.
    index: Option<&'a ScipIndex>,
    names: OnceCell<Rc<DeclaredNames>>,
    functions: OnceCell<Vec<DeclaredFunction>>,
    fixtures: OnceCell<HashSet<String>>,
    unseen: OnceCell<HashSet<String>>,
    types: OnceCell<(Vec<DeclaredType>, DeclaredFields)>,
    field_uses: OnceCell<FieldUses>,
    used_functions: OnceCell<UsedFunctions>,
    used_types: OnceCell<UsedTypes>,
    reach: OnceCell<ExternalReach>,
    resolved: OnceCell<Resolved>,
    compared_types: OnceCell<ContextRefs>,
}

impl<'a> Usage<'a> {
    /// Operation: struct construction, no own calls.
    pub(crate) fn of(
        parsed: &'a [(String, String, syn::File)],
        api: &'a MarkerLines,
        test_helper: &'a MarkerLines,
        workspace: &'a Workspace,
    ) -> Self {
        Self {
            parsed,
            api,
            test_helper,
            workspace,
            helper_files: &NO_FILES,
            test_context: OnceCell::new(),
            index: None,
            names: OnceCell::new(),
            functions: OnceCell::new(),
            fixtures: OnceCell::new(),
            unseen: OnceCell::new(),
            types: OnceCell::new(),
            field_uses: OnceCell::new(),
            used_functions: OnceCell::new(),
            used_types: OnceCell::new(),
            reach: OnceCell::new(),
            resolved: OnceCell::new(),
            compared_types: OnceCell::new(),
        }
    }

    /// Trivial: one field.
    pub(crate) fn with_helper_files(mut self, helper_files: &'a HashSet<String>) -> Self {
        self.helper_files = helper_files;
        self
    }

    /// Trivial: one field.
    pub(crate) fn helper_files(&self) -> &HashSet<String> {
        self.helper_files
    }

    /// The files whose uses are those of tests: test code and test helpers.
    /// Operation: lazy union, no own calls.
    fn test_context(&self) -> &HashSet<String> {
        self.test_context.get_or_init(|| {
            let both = self
                .workspace
                .cfg_test_files
                .iter()
                .chain(self.helper_files);
            both.cloned().collect()
        })
    }

    /// Trivial: one field.
    pub(crate) fn with_index(mut self, index: Option<&'a ScipIndex>) -> Self {
        self.index = index;
        self
    }

    /// Trivial: one lookup around the collection.
    fn names(&self) -> &Rc<DeclaredNames> {
        self.names
            .get_or_init(|| Rc::new(collect_declared_names(self.parsed, &self.workspace.roots)))
    }

    /// Every declared function, with its markers and whether it is test code.
    /// Integration: collect, then mark.
    pub(crate) fn functions(&self) -> &[DeclaredFunction] {
        self.functions.get_or_init(|| {
            let mut declared = super::collect_declared_functions(
                self.parsed,
                &self.workspace.cfg_test_files,
                &self.workspace.roots,
            );
            declared
                .iter_mut()
                .filter(|d| self.workspace.cfg_test_files.contains(&d.file))
                .for_each(|d| d.is_test = true);
            mark_annotated(&mut declared, self.api, |d| d.is_api = true);
            mark_annotated(&mut declared, self.test_helper, |d| d.is_test_helper = true);
            let helpers = declared
                .iter_mut()
                .filter(|d| self.helper_files.contains(&d.file));
            helpers.for_each(|d| d.is_test_helper = true);
            let fixtures = self.fixtures();
            let in_fixture = declared.iter_mut().filter(|d| fixtures.contains(&d.file));
            in_fixture.for_each(|d| d.dead_code_exempt = true);
            let unseen = self.unseen();
            let for_tests = |d: &DeclaredFunction| d.is_test || self.helper_files.contains(&d.file);
            let reached = declared
                .iter_mut()
                .filter(|d| for_tests(d) && unseen.contains(&d.file));
            reached.for_each(|d| d.dead_code_exempt = true);
            declared
        })
    }

    /// The same for every declared type and constant, and for the fields.
    /// Integration: collect, then mark.
    fn types_and_fields(&self) -> &(Vec<DeclaredType>, DeclaredFields) {
        self.types.get_or_init(|| {
            let (mut types, mut fields) = super::collect_declared_types(
                self.parsed,
                &self.workspace.cfg_test_files,
                &self.workspace.roots,
            );
            mark_annotated(&mut types, self.api, |d| d.is_api = true);
            mark_annotated(&mut types, self.test_helper, |d| d.is_test_helper = true);
            mark_annotated(&mut fields.fields, self.api, |d| d.is_api = true);
            mark_annotated(&mut fields.fields, self.test_helper, |d| {
                d.is_test_helper = true
            });
            let helpers = types
                .iter_mut()
                .filter(|d| self.helper_files.contains(&d.file));
            helpers.for_each(|d| d.is_test_helper = true);
            let in_helpers = |d: &&mut DeclaredField| self.helper_files.contains(&d.file);
            fields
                .fields
                .iter_mut()
                .filter(in_helpers)
                .for_each(|d| d.is_test_helper = true);
            mark_with_their_type(&mut fields.fields, &types);
            let fixtures = self.fixtures();
            let types_there = types.iter_mut().filter(|d| fixtures.contains(&d.file));
            types_there.for_each(|d| d.dead_code_exempt = true);
            let fields_there = fields
                .fields
                .iter_mut()
                .filter(|d| fixtures.contains(&d.file));
            fields_there.for_each(|d| d.dead_code_exempt = true);
            let unseen = self.unseen();
            let reached = types.iter_mut().filter(|d| {
                (d.is_test || self.helper_files.contains(&d.file)) && unseen.contains(&d.file)
            });
            reached.for_each(|d| d.dead_code_exempt = true);
            let field_list = &mut fields.fields;
            let reached = field_list.iter_mut().filter(|d| {
                (d.is_test || self.helper_files.contains(&d.file)) && unseen.contains(&d.file)
            });
            reached.for_each(|d| d.dead_code_exempt = true);
            (types, fields)
        })
    }

    /// The files of a `tests/` directory no test target mounts: no code of
    /// the package, so like code under `#[allow(dead_code)]` nothing declared
    /// there is judged, as nothing in test code was before.
    /// Operation: lazy computation, delegated.
    fn fixtures(&self) -> &HashSet<String> {
        self.fixtures.get_or_init(|| {
            let refs: Vec<(&str, &syn::File)> = self
                .parsed
                .iter()
                .map(|(p, _, f)| (p.as_str(), f))
                .collect();
            unmounted_test_files(&refs, &self.workspace.roots)
        })
    }

    /// Trivial: one half.
    pub(crate) fn types(&self) -> &[DeclaredType] {
        &self.types_and_fields().0
    }

    /// Trivial: one half.
    pub(crate) fn fields(&self) -> &[DeclaredField] {
        &self.types_and_fields().1.fields
    }

    /// The types that are compared with a derived `PartialEq`, as far as the
    /// index shows, and those they contain.
    /// Trivial: one lookup around the walk.
    pub(crate) fn compared_types(&self) -> &ContextRefs {
        let contents = || &self.types_and_fields().1.contents;
        self.compared_types
            .get_or_init(|| self.resolved().compared_with(contents()))
    }

    /// Trivial: one lookup around the collection.
    pub(crate) fn field_uses(&self) -> &FieldUses {
        self.field_uses
            .get_or_init(|| FieldUses::of(self.parsed, self.test_context()))
    }

    /// Integration: collect, then settle.
    pub(crate) fn used_functions(&self) -> &UsedFunctions {
        self.used_functions.get_or_init(|| {
            let uses = collect_function_uses(
                self.parsed,
                self.test_context(),
                self.helper_files,
                self.names(),
            );
            uses.settled()
        })
    }

    /// The files whose test code holds code a macro writes unseen
    /// (`unseen_code`): it may use any declaration of that test code, so,
    /// as under `#[allow(dead_code)]`, none of them is judged. Kept with the
    /// declarations: a name of one in the test set would also vouch for a
    /// namesake outside the test code.
    /// Operation: lazy filter over the files, own calls in closures.
    fn unseen(&self) -> &HashSet<String> {
        self.unseen.get_or_init(|| {
            let own_macros = || collect_macro_bodies(self.parsed).into_keys().collect();
            let own_macros: HashSet<String> = own_macros();
            let files: Vec<&syn::File> = self.parsed.iter().map(|(_, _, file)| file).collect();
            let includes = Includes::of(&files);
            // A helper file serves the tests: all of it is test code here.
            let for_tests = |path: &String| {
                self.workspace.cfg_test_files.contains(path) || self.helper_files.contains(path)
            };
            let writes = |(path, _, file): &&(String, String, syn::File)| {
                writes_unseen_code(file, &own_macros, &includes, for_tests(path))
            };
            let files = self.parsed.iter().filter(writes);
            files.map(|(path, _, _)| path.clone()).collect()
        })
    }

    /// Integration: collect, then settle.
    pub(crate) fn used_types(&self) -> &UsedTypes {
        self.used_types.get_or_init(|| {
            let mut graph = collect_reference_graph(self.parsed, self.test_context(), self.names());
            graph.root_production_of(&self.test_types_alone());
            UsedTypes::of(graph)
        })
    }

    /// The names only test code declares types under.
    /// Operation: two passes over the declared types.
    fn test_types_alone(&self) -> HashSet<String> {
        let types = self.types().iter();
        let production: HashSet<&str> = types
            .filter(|d| !d.is_test)
            .map(|d| d.name.as_str())
            .collect();
        let tests = self
            .types()
            .iter()
            .filter(|d| !production.contains(d.name.as_str()));
        tests.map(|d| d.name.clone()).collect()
    }

    /// What can be named from outside the crate.
    /// Trivial: one lookup around the computation.
    pub(crate) fn reach(&self) -> &ExternalReach {
        self.reach
            .get_or_init(|| compute_external_reach(self.parsed, &self.workspace.roots))
    }

    /// What the index says about every function, type and field. Without one it says
    /// nothing about any.
    /// Operation: one lookup around the computation, own calls in closures.
    pub(crate) fn resolved<'s>(&'s self) -> &'s Resolved {
        self.resolved.get_or_init(|| {
            let functions = self.functions().iter();
            let at = |file: &'s str, line, column, name: &'s str| (file, (line, column), name);
            let functions = functions.map(|d| at(&d.file, d.line, d.column, &d.name));
            let types = self.types().iter();
            let types = types.map(|d| at(&d.file, d.line, d.column, &d.name));
            let fields = self.fields().iter();
            let fields = fields.map(|d| at(&d.file, d.line, d.column, &d.name));
            let declared = || functions.chain(types).chain(fields).collect::<Vec<_>>();
            let of = |index| {
                let fields = self.field_uses();
                let code = (self.parsed, self.test_context());
                Resolved::of(index, code, fields, &declared(), &self.workspace.roots)
            };
            self.index.map(of).unwrap_or_default()
        })
    }
}
