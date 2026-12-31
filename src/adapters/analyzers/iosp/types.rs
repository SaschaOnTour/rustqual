/// Severity threshold: violations with more than this many total locations are HIGH.
pub const SEVERITY_HIGH_THRESHOLD: usize = 5;
/// Severity threshold: violations with more than this many total locations are MEDIUM.
pub const SEVERITY_MEDIUM_THRESHOLD: usize = 2;

/// Classification of a function according to IOSP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Classification {
    /// Pure orchestration: calls other functions but contains no own logic.
    Integration,
    /// Pure logic: contains control flow / computation but no calls to own functions.
    Operation,
    /// Violates IOSP: mixes both logic and own function calls.
    Violation {
        logic_locations: Vec<LogicOccurrence>,
        call_locations: Vec<CallOccurrence>,
    },
    /// Neither logic nor own calls (getter, delegation to another crate). The complexity
    /// checks apply all the same.
    Trivial,
}

pub use crate::domain::Severity;

/// A location where deep nesting contributes to complexity.
#[derive(Debug, Clone, Default, PartialEq, Eq, derive_more::Display)]
#[display("{construct} at nesting {nesting_depth} (line {line})")]
pub struct ComplexityHotspot {
    pub line: usize,
    pub nesting_depth: usize,
    pub construct: String,
}

/// A magic number literal found in non-const context.
#[derive(Debug, Clone, Default, PartialEq, Eq, derive_more::Display)]
#[display("{value} (line {line})")]
pub struct MagicNumberOccurrence {
    pub line: usize,
    pub value: String,
}

/// Complexity metrics for a function.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComplexityMetrics {
    pub logic_count: usize,
    pub call_count: usize,
    pub max_nesting: usize,
    pub cognitive_complexity: usize,
    pub cyclomatic_complexity: usize,
    pub hotspots: Vec<ComplexityHotspot>,
    pub magic_numbers: Vec<MagicNumberOccurrence>,
    /// Number of lines in the function body (brace-to-brace).
    pub function_lines: usize,
    /// Number of unsafe blocks in the function body.
    pub unsafe_blocks: usize,
    /// Number of `.unwrap()` calls.
    pub unwrap_count: usize,
    /// Number of `.expect()` calls.
    pub expect_count: usize,
    /// Number of `panic!` / `unreachable!` macro invocations.
    pub panic_count: usize,
    /// Number of `todo!`/`unimplemented!` macro invocations.
    pub todo_count: usize,
    /// All logic occurrences with their line numbers and where each is
    /// evaluated (for TQ-005 coverage analysis).
    pub logic_occurrences: Vec<EvaluatedLogic>,
}

/// A logic occurrence and where it is evaluated: TQ-005 asks a coverage
/// report how often that place ran.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EvaluatedLogic {
    pub kind: String,
    /// The line it is shown at (its keyword or operator).
    pub line: usize,
    /// Where to ask whether it ran, the most telling place first
    /// (`visitor/asks.rs`): the code it waits for before it decides.
    pub asks: Vec<Ask>,
}

/// A place a coverage report is asked about, line and 0-based column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// How often the code at this place ran.
    At((usize, usize)),
    /// Whether any code from the first place up to the second ran: a
    /// macro, whose expansion is not seen, so only a run inside it says
    /// anything.
    Within((usize, usize), (usize, usize)),
}

#[derive(Debug, Clone, PartialEq, Eq, derive_more::Display)]
#[display("{kind} (line {line})")]
pub struct LogicOccurrence {
    pub kind: String, // "if", "match", "for", "while", "loop", "arithmetic", "boolean_op", "?"
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, derive_more::Display)]
#[display("{name} (line {line})")]
pub struct CallOccurrence {
    pub name: String,
    pub line: usize,
    /// The functions declared in a body around it that the call sees.
    pub local: Option<crate::domain::analysis_data::LocalCall>,
}

/// An own call as its imports write it: the path, with the arguments of its
/// type where the call writes them (`crate::model::G<u8>::mk`), and whether
/// it goes through a trait (`<S as T>::a`), kept apart from the path so no
/// character of an argument (`G::<'@'>`) can be taken for one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenCall {
    pub path: String,
    /// `<S as T>::a`: which `impl` answers is the compiler's choice, and
    /// every name rule for it picked a wrong one (#95 resolves it).
    pub through_trait: bool,
}

impl WrittenCall {
    /// A call as written, through no trait.
    /// Operation: construction.
    pub fn plain(path: &str) -> Self {
        Self {
            path: path.to_string(),
            through_trait: false,
        }
    }
}

/// Compute severity from a classification's violation data.
/// Operation: match on classification with arithmetic logic.
pub fn compute_severity(classification: &Classification) -> Option<Severity> {
    if let Classification::Violation {
        logic_locations,
        call_locations,
        ..
    } = classification
    {
        let total = logic_locations.len() + call_locations.len();
        if total > SEVERITY_HIGH_THRESHOLD {
            Some(Severity::High)
        } else if total > SEVERITY_MEDIUM_THRESHOLD {
            Some(Severity::Medium)
        } else {
            Some(Severity::Low)
        }
    } else {
        None
    }
}

// ── Effort score constants ──────────────────────────────────────

/// Weight for logic occurrences in effort score.
pub const EFFORT_LOGIC_WEIGHT: f64 = 1.0;
/// Weight for call occurrences in effort score.
pub const EFFORT_CALL_WEIGHT: f64 = 1.5;
/// Weight for nesting depth in effort score.
pub const EFFORT_NESTING_WEIGHT: f64 = 2.0;

/// What holds a function declared in a body: the outermost function around
/// it, or `None` for the body of a `const` or `static` outside any function.
/// Either way no call outside that body reaches it by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Enclosing {
    pub function: Option<OuterFunction>,
}

/// The outermost function around a function declared in its body: its name
/// as written and where that stands (line, 0-based column), which tells it
/// from a namesake in the same file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OuterFunction {
    pub name: String,
    pub line: usize,
    pub column: usize,
}

/// Result of analyzing a single function.
#[derive(Debug, Clone)]
pub struct FunctionAnalysis {
    pub name: String,
    pub file: String,
    pub line: usize,
    /// 0-based column of the name: with file and line its identity.
    pub column: usize,
    /// Where its header starts, attributes left out: the line and 0-based
    /// column of its visibility or the first word of its signature (`pub`,
    /// `const`, `fn`). A coverage report records the function there.
    pub header: (usize, usize),
    /// Where its body's `{` stands: line and 0-based column. A coverage
    /// report records a function a macro wraps there (`#[async_trait]`).
    pub body: (usize, usize),
    pub classification: Classification,
    /// Optional: the parent impl type (e.g. "MyStruct")
    pub parent_type: Option<String>,
    /// Whether `// qual:allow(iosp)` excuses this function's IOSP violation.
    /// It excuses nothing else: no check of another dimension reads it.
    pub iosp_suppressed: bool,
    /// Complexity metrics (available when function is non-trivial).
    pub complexity: Option<ComplexityMetrics>,
    /// Pre-computed qualified name (e.g. "MyStruct::method" or "free_fn").
    pub qualified_name: String,
    /// Pre-computed severity (only Some for Violations).
    pub severity: Option<Severity>,
    /// Whether cognitive complexity exceeds threshold (set by pipeline).
    pub cognitive_warning: bool,
    /// Whether cyclomatic complexity exceeds threshold (set by pipeline).
    pub cyclomatic_warning: bool,
    /// Whether the magic numbers in this function are reported.
    pub magic_number_warning: bool,
    /// Whether nesting depth exceeds threshold (set by pipeline).
    pub nesting_depth_warning: bool,
    /// Whether function length exceeds threshold (set by pipeline).
    pub function_length_warning: bool,
    /// Whether the function contains unsafe blocks (set by pipeline).
    pub unsafe_warning: bool,
    /// Whether the function contains error-handling issues (set by pipeline).
    pub error_handling_warning: bool,
    /// The own calls a declaration in a body does not answer alone, as
    /// written once each (`b`, `.b()`, `A::g`): resolved by their spelling.
    pub own_calls: Vec<String>,
    /// The own calls that see a function declared in a body around them,
    /// resolved by where they stand.
    pub local_calls: Vec<crate::domain::analysis_data::LocalCall>,
    /// Each own call as its imports write it, by the call as written
    /// (`invoke` → `crate::m::a`), every distinct path in the order of the
    /// calls: two calls written alike under different imports are two
    /// calls. A call no import rewrites is there as written.
    pub call_paths: std::collections::BTreeMap<String, Vec<WrittenCall>>,
    /// The names of its calls through a trait (`<S as T>::a` → `a`), whose
    /// `impl` or default only the compiler knows: no own calls by
    /// themselves (`<u64 as From<u8>>::from` is none, as `u64::from` is
    /// none), but each may be a link of a `qual:recursive` ring to any
    /// function of its name (`app::recursion`).
    pub trait_calls: Vec<String>,
    /// Where the functions its calls reach stand, as the call graph draws
    /// them: filled once every call is resolved (`app::call_targets`).
    pub callees: Vec<crate::domain::FunctionPlace>,
    /// Number of non-self parameters (for SRP-004 parameter count check).
    pub parameter_count: usize,
    /// Whether the function takes `self`: only such a one can be called as
    /// a method (`x.f()`).
    pub has_receiver: bool,
    /// Whether this function is inside a trait impl (trait impls can't change their signature).
    pub is_trait_impl: bool,
    /// For a function declared in a body, what holds it: the outermost
    /// function around it is what the module-cohesion graph attributes its
    /// calls to, and the body the only place a call to it can stand. `None`
    /// for a function declared outside every body.
    pub enclosing: Option<Enclosing>,
    /// Whether this function is a test (`#[test]` or inside `#[cfg(test)]`).
    pub is_test: bool,
    /// Estimated refactoring effort for violations (None for non-violations).
    pub effort_score: Option<f64>,
}

impl FunctionAnalysis {
    /// Where its name stands: what a finding about it names.
    pub fn place(&self) -> crate::domain::FunctionPlace {
        crate::domain::FunctionPlace::new(&self.file, self.line, self.column)
    }
}
