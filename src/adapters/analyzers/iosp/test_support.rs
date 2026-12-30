//! Shared `FunctionAnalysis` fixture. It lives next to the type, where the
//! analyzer, reporter and app tests may all import it from.

use super::{compute_severity, Classification, FunctionAnalysis};

/// A `FunctionAnalysis` for `name` with the given classification and all
/// warning/metric fields defaulted (file `test.rs`, line 1, no complexity).
pub(crate) fn make_result(name: &str, classification: Classification) -> FunctionAnalysis {
    let severity = compute_severity(&classification);
    FunctionAnalysis {
        enclosing: None,
        has_receiver: false,
        name: name.to_string(),
        file: "test.rs".to_string(),
        line: 1,
        column: 0,
        header: (1, 0),
        body: (1, 0),
        export_name: None,
        trait_path: None,
        trait_spelled: None,
        classification,
        iosp_suppressed: false,
        complexity: None,
        qualified_name: name.to_string(),
        severity,
        cognitive_warning: false,
        cyclomatic_warning: false,
        magic_number_warning: false,
        nesting_depth_warning: false,
        function_length_warning: false,
        unsafe_warning: false,
        error_handling_warning: false,
        own_calls: vec![],
        local_calls: vec![],
        call_paths: Default::default(),
        callees: Vec::new(),
        parameter_count: 0,
        parent_type: None,
        is_trait_impl: false,
        is_test: false,
        effort_score: None,
    }
}
