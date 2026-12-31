use syn::visit::Visit;
use syn::ItemImpl;

use crate::adapters::shared::project_scope::ProjectScope;
use crate::config::Config;
use crate::domain::analysis_data::LocalCall;

use super::fixed_value::is_fixed_value;
use super::local_items::{declared_in, LocalFn};
use super::nested::lines_of_items;
use super::types::{
    CallOccurrence, Classification, ComplexityMetrics, EvaluatedLogic, LogicOccurrence, WrittenCall,
};
use super::value_bindings::parameters_of;
use super::visitor::BodyVisitor;

/// Deduplicate call occurrences, keeping only the first occurrence per name.
pub(crate) fn dedup_calls(calls: Vec<CallOccurrence>) -> Vec<CallOccurrence> {
    let mut seen = std::collections::HashSet::new();
    calls
        .into_iter()
        .filter(|c| seen.insert((c.name.clone(), c.local.clone())))
        .collect()
}

/// Classify based on collected logic and call findings.
/// Operation: pure logic (match on booleans).
pub(crate) fn classify_from_findings(
    logic: Vec<LogicOccurrence>,
    own_calls: Vec<CallOccurrence>,
) -> Classification {
    let has_logic = !logic.is_empty();
    let has_own_calls = !own_calls.is_empty();

    match (has_logic, has_own_calls) {
        (false, true) => Classification::Integration,
        (true, false) => Classification::Operation,
        (false, false) => Classification::Trivial,
        (true, true) => Classification::Violation {
            logic_locations: logic,
            call_locations: own_calls,
        },
    }
}

/// A function's own calls: those its spelling resolves, as written once
/// each, those that see a function declared in a body around them, and for
/// a call its imports write otherwise, that path (`invoke` →
/// `crate::m::a`); then the names of its calls through a trait, links of a
/// ring only.
pub(crate) type OwnCalls = (
    Vec<String>,
    Vec<LocalCall>,
    std::collections::BTreeMap<String, Vec<WrittenCall>>,
    Vec<String>,
);

/// Build classification result from a BodyVisitor's collected data. A call
/// a local declaration answers alone is no call by spelling.
/// Integration: orchestrates classify_from_findings, dedup_calls.
pub(crate) fn build_classification_result(
    logic: Vec<LogicOccurrence>,
    own_calls: Vec<CallOccurrence>,
    metrics: ComplexityMetrics,
) -> (Classification, Option<ComplexityMetrics>, OwnCalls) {
    let deduped = dedup_calls(own_calls);
    let by_spelling = deduped
        .iter()
        .filter(|c| c.local.as_ref().is_none_or(|l| !l.only));
    let mut names: Vec<String> = Vec::new();
    by_spelling.for_each(|c| {
        if !names.contains(&c.name) {
            names.push(c.name.clone());
        }
    });
    let local: Vec<LocalCall> = deduped.iter().filter_map(|c| c.local.clone()).collect();
    let classification = classify_from_findings(logic, deduped);
    let paths = std::collections::BTreeMap::new();
    (
        classification,
        Some(metrics),
        (names, local, paths, Vec::new()),
    )
}

/// What a function body is classified against: its name, the type its
/// methods are looked up in, its signature, and the functions the blocks
/// around it declare, outermost first.
pub struct Declared<'a> {
    pub name: &'a str,
    pub parent_type: Option<&'a str>,
    pub sig: &'a syn::Signature,
    pub outer: &'a [Vec<LocalFn>],
}

/// Analyze a single function body and classify it.
/// Integration: orchestrates BodyVisitor, is_fixed_value, build_classification_result.
pub fn classify_function(
    body: &syn::Block,
    config: &Config,
    scope: &ProjectScope,
    declared: Declared<'_>,
) -> (Classification, Option<ComplexityMetrics>, OwnCalls) {
    let param_types = super::function_parts::extract_param_types(declared.sig);
    let (name, parent) = (Some(declared.name), declared.parent_type);
    let mut visitor = BodyVisitor::new(config, scope, name, parent, param_types);
    visitor.visible = declared.outer.to_vec();
    visitor.visible.push(parameters_of(declared.sig));
    visitor.visible.push(declared_in(body));
    body.stmts.iter().for_each(|stmt| visitor.visit_stmt(stmt));
    let fixed = is_fixed_value(declared.sig, body);
    let paths = std::mem::take(&mut visitor.call_paths);
    let trait_calls = std::mem::take(&mut visitor.trait_calls);
    let (logic, own_calls, metrics) = measured(visitor, body, fixed);
    let (classification, metrics, mut own) = build_classification_result(logic, own_calls, metrics);
    // Every distinct path a name is written as, in the order of the calls.
    let mut by_name = std::collections::BTreeMap::<String, Vec<WrittenCall>>::new();
    paths
        .into_iter()
        .filter(|(name, _)| own.0.contains(name))
        .for_each(|(name, path)| {
            let known = by_name.entry(name).or_default();
            if !known.contains(&path) {
                known.push(path);
            }
        });
    own.2 = by_name;
    own.3 = trait_calls;
    (classification, metrics, own)
}

/// What the walk found, as metrics. A trivial function that gives back a `fixed`
/// value has no magic numbers.
/// Operation: assembly, no own calls.
fn measured(
    visitor: BodyVisitor<'_>,
    body: &syn::Block,
    fixed: bool,
) -> (Vec<LogicOccurrence>, Vec<CallOccurrence>, ComplexityMetrics) {
    let logic = visitor.logic;
    let own_calls = visitor.own_calls;
    let is_trivial = logic.is_empty() && own_calls.is_empty();
    let magic_numbers = match is_trivial && fixed {
        true => Vec::new(),
        false => visitor.magic_numbers,
    };
    let open_line = body.brace_token.span.open().start().line;
    let close_line = body.brace_token.span.close().end().line;
    // What a function declared in the body takes is its own, but not a line
    // this function's braces stand on too.
    let items_of = |body: &syn::Block| lines_of_items(body);
    let items = items_of(body);
    let inside = |line: &&usize| (open_line + 1..close_line).contains(*line);
    let theirs = items.iter().filter(inside).count();
    let function_lines = close_line.saturating_sub(open_line) + 1 - theirs;
    let logic_occurrences: Vec<EvaluatedLogic> = logic
        .iter()
        .zip(&visitor.logic_at)
        .map(|(lo, asks)| EvaluatedLogic {
            kind: lo.kind.clone(),
            line: lo.line,
            asks: asks.clone(),
        })
        .collect();
    let metrics = ComplexityMetrics {
        logic_count: logic.len(),
        call_count: own_calls.len(),
        max_nesting: visitor.max_nesting,
        cognitive_complexity: visitor.cognitive_complexity,
        cyclomatic_complexity: visitor.cyclomatic_complexity,
        hotspots: visitor.complexity_hotspots,
        magic_numbers,
        function_lines,
        unsafe_blocks: visitor.unsafe_block_count,
        unwrap_count: visitor.unwrap_count,
        expect_count: visitor.expect_count,
        panic_count: visitor.panic_count,
        todo_count: visitor.todo_count,
        logic_occurrences,
    };
    (logic, own_calls, metrics)
}

/// Extract the type name from an impl block, including generic parameters.
/// Parentheses and invisible groups are looked through (`impl (A)` is `A`);
/// a type no path names is spelled as Rust qualifies it, `<dyn T>`, `<&A>`.
/// Operation: unwrapping and spelling logic.
pub(crate) fn extract_type_name(item_impl: &ItemImpl) -> Option<String> {
    let mut self_ty = &*item_impl.self_ty;
    while let syn::Type::Paren(syn::TypeParen { elem, .. })
    | syn::Type::Group(syn::TypeGroup { elem, .. }) = self_ty
    {
        self_ty = elem;
    }
    let syn::Type::Path(tp) = self_ty else {
        let spelled = quote::quote!(#self_ty).to_string();
        let compact = spelled
            .replace("& ", "&")
            .replace(" (", "(")
            .replace("( ", "(")
            .replace(" )", ")")
            .replace(" < ", "<")
            .replace(" >", ">")
            .replace(" ,", ",");
        return Some(format!("<{compact}>"));
    };
    tp.path.segments.last().map(|s| {
        let name = s.ident.to_string();
        match &s.arguments {
            syn::PathArguments::AngleBracketed(args) => {
                let params: Vec<String> = args
                    .args
                    .iter()
                    .map(|a| quote::quote!(#a).to_string())
                    .collect();
                format!("{name}<{}>", params.join(","))
            }
            _ => name,
        }
    })
}
