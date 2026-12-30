//! The parts a `FunctionAnalysis` is built from: what the signature says,
//! and the classification with what it costs to fix.

use super::classify;
use super::types::{
    compute_severity, Classification, ComplexityMetrics, FunctionAnalysis, EFFORT_CALL_WEIGHT,
    EFFORT_LOGIC_WEIGHT, EFFORT_NESTING_WEIGHT,
};

/// Extract simple type names from function parameters for receiver type resolution.
/// Operation: iteration + pattern matching on type AST, no own calls.
pub(super) fn extract_param_types(
    sig: &syn::Signature,
) -> std::collections::HashMap<String, String> {
    sig.inputs
        .iter()
        .filter_map(|arg| {
            if let syn::FnArg::Typed(pt) = arg {
                let name = if let syn::Pat::Ident(pi) = &*pt.pat {
                    pi.ident.to_string()
                } else {
                    return None;
                };
                extract_simple_type(&pt.ty).map(|t| (name, t))
            } else {
                None
            }
        })
        .collect()
}

/// Extract the simple type name from a type, unwrapping references and mutability.
/// Operation: recursive pattern matching, no own calls.
fn extract_simple_type(ty: &syn::Type) -> Option<String> {
    match ty {
        syn::Type::Reference(r) => extract_simple_type(&r.elem),
        syn::Type::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
        _ => None,
    }
}

/// Count non-self parameters in a function signature.
/// Operation: simple iteration + filtering logic.
pub(super) fn count_non_self_params(sig: &syn::Signature) -> usize {
    sig.inputs
        .iter()
        .filter(|arg| matches!(arg, syn::FnArg::Typed(_)))
        .count()
}

/// Raw inputs for assembling a `FunctionAnalysis`. Groups the seven fields that
/// map 1:1 into the record so the factory takes one cohesive value instead of a
/// long parameter list.
pub(super) struct FunctionParts {
    pub(super) name: String,
    pub(super) file: String,
    pub(super) line: usize,
    pub(super) column: usize,
    pub(super) classification: Classification,
    pub(super) parent_type: Option<String>,
    pub(super) complexity: Option<ComplexityMetrics>,
    pub(super) own_calls: classify::OwnCalls,
}

/// Construct a FunctionAnalysis with pre-computed qualified_name and severity.
/// Operation: string formatting + severity computation logic, no own calls.
pub(super) fn build_function_analysis(parts: FunctionParts) -> FunctionAnalysis {
    let FunctionParts {
        name,
        file,
        line,
        column,
        classification,
        parent_type,
        complexity,
        own_calls: (own_calls, local_calls, call_paths),
    } = parts;
    let qualified_name = parent_type
        .as_ref()
        .map(|parent| format!("{parent}::{name}"))
        .unwrap_or_else(|| name.clone());
    let (severity_of, effort_of) = (compute_severity, effort_score);
    let severity = severity_of(&classification);
    let effort_score = effort_of(&classification, complexity.as_ref());
    FunctionAnalysis {
        enclosing: None,
        has_receiver: false,
        name,
        file,
        line,
        column,
        header: (line, column),
        body: (line, column),
        export_name: None,
        trait_path: None,
        trait_spelled: None,
        classification,
        parent_type,
        iosp_suppressed: false,
        complexity,
        qualified_name,
        severity,
        cognitive_warning: false,
        cyclomatic_warning: false,
        magic_number_warning: false,
        nesting_depth_warning: false,
        function_length_warning: false,
        unsafe_warning: false,
        error_handling_warning: false,
        own_calls,
        local_calls,
        call_paths,
        callees: Vec::new(),
        parameter_count: 0,
        is_trait_impl: false,
        is_test: false,
        effort_score,
    }
}

/// How much a violation takes to fix: its logic, its calls, its nesting.
/// Operation: weighted sum.
fn effort_score(c: &Classification, complexity: Option<&ComplexityMetrics>) -> Option<f64> {
    let Classification::Violation {
        logic_locations,
        call_locations,
        ..
    } = c
    else {
        return None;
    };
    let nesting = complexity.map_or(0, |c| c.max_nesting);
    Some(
        logic_locations.len() as f64 * EFFORT_LOGIC_WEIGHT
            + call_locations.len() as f64 * EFFORT_CALL_WEIGHT
            + nesting as f64 * EFFORT_NESTING_WEIGHT,
    )
}
