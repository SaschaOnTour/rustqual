//! Per-function record consumed by the IOSP and Complexity dimensions.
//!
//! `FunctionRecord` is the typed state-of-codebase representation of a
//! single analyzed function. It carries everything reporters need to
//! render the per-function view — both classification (IOSP lens) and
//! raw complexity metrics (Complexity lens) — plus identity and a few
//! cross-cutting flags (`is_test`, `suppressed`, …).
//!
//! Violation-specific detail (logic_locations, call_locations) lives on
//! `IospFinding`, not here. `FunctionRecord` is state, not findings.

use crate::domain::Severity;

/// Classification of a function according to IOSP. Mirrors the analyzer's
/// `Classification` but without the `Violation` variant's per-occurrence
/// payload, which lives on `IospFinding` instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FunctionClassification {
    Integration,
    Operation,
    Trivial,
    Violation,
}

/// One nesting hotspot inside a function (line + depth + construct kind).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NestingHotspot {
    pub line: usize,
    pub nesting_depth: usize,
    pub construct: String,
}

/// One magic-number occurrence (line + value).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MagicNumberOccurrence {
    pub line: usize,
    pub value: String,
}

/// Raw complexity metrics for a function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComplexityMetricsRecord {
    pub cognitive_complexity: usize,
    pub cyclomatic_complexity: usize,
    pub max_nesting: usize,
    pub function_lines: usize,
    pub unsafe_blocks: usize,
    pub unwrap_count: usize,
    pub expect_count: usize,
    pub panic_count: usize,
    pub todo_count: usize,
    /// IOSP-classifier counts. Carried here so reporters that show
    /// per-function complexity surface them as part of the same
    /// record (legacy JSON schema exposes them under `complexity`).
    pub logic_count: usize,
    pub call_count: usize,
    pub hotspots: Vec<NestingHotspot>,
    pub magic_numbers: Vec<MagicNumberOccurrence>,
}

/// The limits a function is measured against. `None` where no limit applies:
/// the check is switched off, or does not hold for this function (a trait
/// impl cannot change its parameters).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FunctionLimits {
    pub function_lines: Option<usize>,
    pub cognitive: Option<usize>,
    pub cyclomatic: Option<usize>,
    pub nesting: Option<usize>,
    pub parameters: Option<usize>,
}

impl FunctionLimits {
    /// Whether `value` is over `limit`. A value at the limit passes.
    pub fn over(limit: Option<usize>, value: usize) -> bool {
        limit.is_some_and(|limit| value > limit)
    }
}

/// State record for a single analyzed function.
#[derive(Debug, Clone, PartialEq)]
pub struct FunctionRecord {
    /// Function identity: file, line and column of its name.
    pub name: String,
    pub file: String,
    pub line: usize,
    pub column: usize,
    /// Pre-computed `MyStruct::method` or `free_fn` form.
    pub qualified_name: String,
    /// Parent impl type when the function is a method (e.g. `MyStruct`).
    pub parent_type: Option<String>,

    /// IOSP classification.
    pub classification: FunctionClassification,

    /// Severity of the IOSP violation, if any (mirrors what the IOSP
    /// finding carries — present here too so reporters that show the
    /// per-function lens don't need to cross-reference findings).
    pub severity: Option<Severity>,

    /// Raw complexity metrics. Every analysed function has them.
    pub complexity: Option<ComplexityMetricsRecord>,
    /// What the metrics and the parameter count are measured against.
    pub limits: FunctionLimits,

    /// Function shape.
    pub parameter_count: usize,
    /// Whether the function takes `self`: only such a one can be called as
    /// a method (`x.f()`).
    pub has_receiver: bool,
    /// The own calls a declaration in a body does not answer alone, as
    /// written (`b`, `.b()`, `A::g`): resolved by their spelling.
    pub own_calls: Vec<String>,
    /// The own calls that see a function declared in a body, resolved by
    /// where they stand.
    pub local_calls: Vec<LocalCall>,
    /// For a function declared in a body, where the name of the outermost
    /// function around it stands (line, column, in the same file): the
    /// only body a call to it can stand in.
    pub enclosing: Option<(usize, usize)>,
    pub is_trait_impl: bool,
    /// Refactoring effort estimate, populated for violations only.
    pub effort_score: Option<f64>,

    /// Whether `// qual:allow(iosp)` excuses the IOSP violation; it excuses
    /// nothing else.
    pub iosp_suppressed: bool,
}

/// An own call that sees functions declared in a body around it: what it
/// reaches is known by where it stands, not by its name alone.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LocalCall {
    /// The call as written: `b`, `.b()`, `S::b`.
    pub name: String,
    /// Where the names of the functions it can reach stand (line, 0-based
    /// column, in the caller's file).
    pub places: Vec<(usize, usize)>,
    /// Whether it reaches nothing else: a local `fn b` hides every other
    /// `b`. A method call (`x.b()`) may still be another type's method.
    pub only: bool,
}

impl FunctionRecord {
    /// Where its name stands: what a finding about it names.
    pub fn place(&self) -> crate::domain::FunctionPlace {
        crate::domain::FunctionPlace::new(&self.file, self.line, self.column)
    }
}
