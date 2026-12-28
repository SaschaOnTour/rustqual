//! The limits a function is measured against, chosen in one place: the
//! checks, the findings and every output read them from here, so a value,
//! its limit and the finding about it cannot disagree.

use crate::adapters::analyzers::iosp::FunctionAnalysis;
use crate::config::Config;
use crate::domain::analysis_data::FunctionLimits;

/// The limits of `f` under `config`. A test function's length is measured
/// against `[tests].max_function_lines`, which defaults to the production
/// limit; a trait impl's parameters are the trait's, so they have none.
/// Operation: field reads and two conditions.
pub(crate) fn function_limits(f: &FunctionAnalysis, config: &Config) -> FunctionLimits {
    let cx = &config.complexity;
    let test_lines = config.tests.max_function_lines.filter(|_| f.is_test);
    let on = |limit: usize| cx.enabled.then_some(limit);
    FunctionLimits {
        function_lines: on(test_lines.unwrap_or(cx.max_function_lines)),
        cognitive: on(cx.max_cognitive),
        cyclomatic: on(cx.max_cyclomatic),
        nesting: on(cx.max_nesting_depth),
        parameters: (config.srp.enabled && !f.is_trait_impl).then_some(config.srp.max_parameters),
    }
}
