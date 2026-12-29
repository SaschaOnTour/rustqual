//! Per-dimension JSON payload types. Plain DTOs: field names are the wire
//! format, so a rename here is a breaking change for every consumer.

use std::collections::BTreeMap;

use crate::adapters::analyzers::iosp::Severity;

#[derive(serde::Serialize)]
pub(crate) struct JsonCoupling {
    pub(crate) modules: Vec<JsonCouplingModule>,
    pub(crate) cycles: Vec<Vec<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) sdp_violations: Vec<JsonSdpViolation>,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonSdpViolation {
    pub(crate) from_module: String,
    pub(crate) to_module: String,
    pub(crate) from_instability: f64,
    pub(crate) to_instability: f64,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonCouplingModule {
    pub(crate) name: String,
    pub(crate) afferent: usize,
    pub(crate) efferent: usize,
    pub(crate) instability: f64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) breaches: Vec<JsonCouplingBreach>,
}

/// A limit the module exceeds (CP-003): `instability`, `fan_in` or `fan_out`.
#[derive(serde::Serialize)]
pub(crate) struct JsonCouplingBreach {
    pub(crate) limit: &'static str,
    pub(crate) value: f64,
    pub(crate) max: f64,
}

/// An open complexity finding: `kind` is the AI category
/// (`cognitive_complexity`, `long_function`, …), `value` what was measured and
/// `max` the limit it exceeds; `message` names the function. A magic number,
/// an `unsafe` block or an error-handling finding has no limit to speak of:
/// its value and max say only that it is there, `message` says what it is.
#[derive(serde::Serialize)]
pub(crate) struct JsonComplexityFinding {
    pub(crate) file: String,
    pub(crate) line: usize,
    pub(crate) message: String,
    /// The function, as every finding about it names it, and where its name
    /// stands (1-based): the finding's own line is the function's for a
    /// limit, a body line for a magic number.
    pub(crate) function: String,
    pub(crate) function_line: usize,
    pub(crate) function_column: usize,
    pub(crate) kind: &'static str,
    pub(crate) value: usize,
    pub(crate) max: usize,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonFunction {
    pub(crate) name: String,
    /// The name every finding about the function gives it: with its inline
    /// modules and its type (`a::Cache<K>::get`).
    pub(crate) qualified_name: String,
    pub(crate) file: String,
    pub(crate) line: usize,
    /// Column of the name, 1-based as `line`: with file and line it says
    /// which function this is, since two can share a line.
    pub(crate) column: usize,
    pub(crate) parent_type: Option<String>,
    pub(crate) classification: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) severity: Option<Severity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) suppressed: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) logic: Vec<BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) calls: Vec<BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) complexity: Option<JsonComplexity>,
    pub(crate) parameter_count: usize,
    /// What each measured value is held against, named like the value;
    /// `null` where no limit applies.
    pub(crate) limits: JsonLimits,
    pub(crate) is_trait_impl: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) effort_score: Option<f64>,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonLimits {
    pub(crate) function_lines: Option<usize>,
    pub(crate) cognitive_complexity: Option<usize>,
    pub(crate) cyclomatic_complexity: Option<usize>,
    pub(crate) max_nesting: Option<usize>,
    pub(crate) parameter_count: Option<usize>,
}

/// One analysed file's production lines and the length it may have.
#[derive(serde::Serialize)]
pub(crate) struct JsonFile {
    pub(crate) file: String,
    pub(crate) production_lines: usize,
    pub(crate) length_limit: usize,
    /// At `[srp].nearly_full` of its limit or more, but not over it.
    pub(crate) nearly_full: bool,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonComplexity {
    pub(crate) logic_count: usize,
    pub(crate) call_count: usize,
    pub(crate) max_nesting: usize,
    pub(crate) cognitive_complexity: usize,
    pub(crate) cyclomatic_complexity: usize,
    pub(crate) function_lines: usize,
    pub(crate) unsafe_blocks: usize,
    pub(crate) unwrap_count: usize,
    pub(crate) expect_count: usize,
    pub(crate) panic_count: usize,
    pub(crate) todo_count: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) hotspots: Vec<JsonHotspot>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) magic_numbers: Vec<JsonMagicNumber>,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonHotspot {
    pub(crate) line: usize,
    pub(crate) nesting_depth: usize,
    pub(crate) construct: String,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonMagicNumber {
    pub(crate) line: usize,
    pub(crate) value: String,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonDuplicateGroup {
    pub(crate) kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) similarity: Option<f64>,
    pub(crate) entries: Vec<JsonDuplicateEntry>,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonDuplicateEntry {
    pub(crate) name: String,
    pub(crate) qualified_name: String,
    pub(crate) file: String,
    pub(crate) line: usize,
    /// Column of the function's name, 1-based.
    pub(crate) column: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) side: Option<u8>,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonDeadCodeWarning {
    pub(crate) function_name: String,
    pub(crate) qualified_name: String,
    pub(crate) file: String,
    pub(crate) line: usize,
    /// Column of the function's name, 1-based.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) column: Option<usize>,
    pub(crate) kind: String,
    pub(crate) suggestion: String,
}

/// DRY-006 and DRY-007. Kept apart from `dead_code` rather than folded into it: a machine
/// consumer reading `function_name` must not be handed a struct name.
#[derive(serde::Serialize)]
pub(crate) struct JsonDeadTypeWarning {
    pub(crate) name: String,
    /// `struct`, `enum`, `union`, `type alias`, `const`, `static` or `field`.
    pub(crate) item: String,
    pub(crate) file: String,
    pub(crate) line: usize,
    /// Column of the declaration's name, 1-based.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) column: Option<usize>,
    pub(crate) kind: String,
    pub(crate) suggestion: String,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonFragmentGroup {
    pub(crate) statement_count: usize,
    pub(crate) entries: Vec<JsonFragmentEntry>,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonFragmentEntry {
    pub(crate) function_name: String,
    pub(crate) qualified_name: String,
    pub(crate) file: String,
    pub(crate) start_line: usize,
    pub(crate) end_line: usize,
    /// Where the name of the function the fragment is in stands, 1-based.
    pub(crate) function_line: usize,
    pub(crate) function_column: usize,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonBoilerplateFind {
    pub(crate) pattern_id: String,
    pub(crate) file: String,
    pub(crate) line: usize,
    /// Column of what the finding is about, 1-based.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) column: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) struct_name: Option<String>,
    /// The method it is about, as every finding about it names it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) function: Option<String>,
    pub(crate) description: String,
    pub(crate) suggestion: String,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonSrp {
    pub(crate) struct_warnings: Vec<JsonSrpWarning>,
    pub(crate) module_warnings: Vec<JsonModuleSrpWarning>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) param_warnings: Vec<JsonParamSrpWarning>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) name_warnings: Vec<JsonNameSrpWarning>,
}

/// A module whose name says nothing about its content (SRP-004).
#[derive(serde::Serialize)]
pub(crate) struct JsonNameSrpWarning {
    pub(crate) module: String,
    pub(crate) file: String,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonParamSrpWarning {
    pub(crate) function_name: String,
    pub(crate) file: String,
    pub(crate) line: usize,
    /// Column of the function's name, 1-based.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) column: Option<usize>,
    pub(crate) parameter_count: usize,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonSrpWarning {
    pub(crate) struct_name: String,
    pub(crate) file: String,
    pub(crate) line: usize,
    pub(crate) lcom4: usize,
    pub(crate) field_count: usize,
    pub(crate) method_count: usize,
    pub(crate) fan_out: usize,
    pub(crate) composite_score: f64,
    pub(crate) clusters: Vec<JsonSrpCluster>,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonSrpCluster {
    pub(crate) methods: Vec<String>,
    pub(crate) fields: Vec<String>,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonModuleSrpWarning {
    pub(crate) module: String,
    pub(crate) file: String,
    pub(crate) production_lines: usize,
    pub(crate) length_score: f64,
    pub(crate) independent_clusters: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) cluster_names: Vec<Vec<String>>,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonTqWarning {
    pub(crate) file: String,
    pub(crate) line: usize,
    /// Column of the function's name, 1-based.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) column: Option<usize>,
    pub(crate) function_name: String,
    pub(crate) kind: String,
    /// How *this* finding was answered — see `domain::findings::CoverageEvidence`.
    /// The summary's `coverage` describes the run, not this function.
    pub(crate) coverage: String,
    pub(crate) suppressed: bool,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonStructuralWarning {
    pub(crate) file: String,
    pub(crate) line: usize,
    /// Column of the method's name, 1-based, for a check of one method.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) column: Option<usize>,
    pub(crate) name: String,
    pub(crate) code: String,
    pub(crate) dimension: String,
    pub(crate) detail: String,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonRepeatedMatchGroup {
    pub(crate) enum_name: String,
    pub(crate) entries: Vec<JsonRepeatedMatchEntry>,
}

#[derive(serde::Serialize)]
pub(crate) struct JsonRepeatedMatchEntry {
    pub(crate) file: String,
    pub(crate) line: usize,
    pub(crate) function_name: String,
    /// Where the name of the function the match is in stands, 1-based.
    pub(crate) function_line: usize,
    pub(crate) function_column: usize,
    pub(crate) arm_count: usize,
}
