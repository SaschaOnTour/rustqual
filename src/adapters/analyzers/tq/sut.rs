use std::collections::HashSet;

use crate::adapters::analyzers::dry::body_uses::TestUses;
use crate::adapters::shared::declared_function::{unscoped, DeclaredFunction};
use crate::adapters::shared::project_scope::ProjectScope;

use super::{TqWarning, TqWarningKind};

/// Detect test functions that do not call any production function (TQ-002).
/// Operation: compares what each test uses against known prod functions.
pub(crate) fn detect_no_sut_tests(
    tests: &[TestUses],
    scope: &ProjectScope,
    declared_fns: &[DeclaredFunction],
    reaches_prod: &HashSet<String>,
) -> Vec<TqWarning> {
    // Build set of known production function names
    let prod_fn_names: HashSet<&str> = declared_fns
        .iter()
        .filter(|f| !f.is_test)
        .map(|f| f.name.as_str())
        .collect();
    // `Meters(1)` calls a constructor, and so counts as the type it builds.
    // A function the test declares counts as a helper beside it would, by
    // its name, whatever it uses.
    let is_sut = |name: &String| {
        prod_fn_names.contains(name.as_str())
            || scope.functions.contains(&unscoped(name))
            || scope.methods.contains(name)
            || reaches_prod.contains(name)
            || scope.types.contains(name)
    };
    let touches_nothing = |test: &&TestUses| {
        !test.functions.iter().any(is_sut) && test.types.is_disjoint(&scope.types)
    };
    tests
        .iter()
        .filter(touches_nothing)
        .map(|test| TqWarning {
            file: test.file.clone(),
            line: test.line,
            column: test.column,
            function_name: test.name.clone(),
            kind: TqWarningKind::NoSut,
            suppressed: false,
        })
        .collect()
}
