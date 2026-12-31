//! SRP-dimension projection: struct cohesion + module length + parameter
//! count → typed `Vec<SrpFinding>`.

use super::FunctionNames;
use crate::adapters::analyzers::srp::{
    ModuleSrpWarning, NameSrpWarning, ParamSrpWarning, SrpAnalysis, SrpWarning,
};
use crate::adapters::analyzers::structural::{StructuralAnalysis, StructuralWarning};
use crate::domain::findings::{SrpFinding, SrpFindingDetails, SrpFindingKind};
use crate::domain::{Dimension, Finding, FunctionPlace, Severity};

const DIM: Dimension = Dimension::Srp;
const SEV: Severity = Severity::Medium;

/// Project SRP analyzer output into typed SrpFinding entries.
///
/// Includes both the SRP-native warnings (struct cohesion, module
/// length, parameter count) and the structural binary checks that
/// belong to SRP (BTC/SLM/NMS).
pub(crate) fn project_srp(
    srp: Option<&SrpAnalysis>,
    structural: Option<&StructuralAnalysis>,
    names: &FunctionNames,
) -> Vec<SrpFinding> {
    let mut out = Vec::new();
    if let Some(srp) = srp {
        out.extend(srp.struct_warnings.iter().map(project_struct));
        out.extend(srp.module_warnings.iter().map(project_module));
        out.extend(srp.param_warnings.iter().map(project_param));
        out.extend(srp.name_warnings.iter().map(project_name));
    }
    if let Some(s) = structural {
        s.warnings
            .iter()
            .filter(|w| w.dimension == Dimension::Srp)
            .for_each(|w| out.push(project_structural(w, names)));
    }
    out
}

fn project_struct(w: &SrpWarning) -> SrpFinding {
    SrpFinding {
        function: None,
        common: Finding {
            file: w.file.clone(),
            line: w.line,
            column: None,
            rule_id: "srp/struct_cohesion".into(),
            message: format!(
                "{}: low cohesion (LCOM4={}, fields={}, methods={})",
                w.struct_name, w.lcom4, w.field_count, w.method_count
            ),
            severity: SEV,
            suppressed: w.suppressed,
        },
        kind: SrpFindingKind::StructCohesion,
        details: SrpFindingDetails::StructCohesion {
            struct_name: w.struct_name.clone(),
            lcom4: w.lcom4,
            field_count: w.field_count,
            method_count: w.method_count,
            fan_out: w.fan_out,
            composite_score: w.composite_score,
            clusters: w
                .clusters
                .iter()
                .map(|c| crate::domain::findings::ResponsibilityCluster {
                    methods: c.methods.clone(),
                    fields: c.fields.clone(),
                })
                .collect(),
        },
    }
}

fn project_module(w: &ModuleSrpWarning) -> SrpFinding {
    SrpFinding {
        function: None,
        common: Finding {
            file: w.file.clone(),
            line: 1,
            column: None,
            rule_id: "srp/module_length".into(),
            message: format!(
                "{}: {} production lines, {} independent clusters",
                w.module, w.production_lines, w.independent_clusters
            ),
            severity: SEV,
            suppressed: w.suppressed,
        },
        kind: SrpFindingKind::ModuleLength,
        details: SrpFindingDetails::ModuleLength {
            module: w.module.clone(),
            production_lines: w.production_lines,
            length_limit: w.length_limit,
            independent_clusters: w.independent_clusters,
            cluster_names: w.cluster_names.clone(),
            length_score: w.length_score,
        },
    }
}

fn project_param(w: &ParamSrpWarning) -> SrpFinding {
    SrpFinding {
        common: Finding {
            file: w.file.clone(),
            line: w.line,
            column: Some(w.column),
            rule_id: "srp/parameter_count".into(),
            message: format!("{}: {} parameters", w.function_name, w.parameter_count),
            severity: SEV,
            suppressed: w.suppressed,
        },
        kind: SrpFindingKind::ParameterCount,
        details: SrpFindingDetails::ParameterCount {
            function_name: w.function_name.clone(),
            parameter_count: w.parameter_count,
        },
        function: Some(w.function_name.clone()),
    }
}

fn project_name(w: &NameSrpWarning) -> SrpFinding {
    SrpFinding {
        function: None,
        common: Finding {
            file: w.file.clone(),
            line: 1,
            column: None,
            rule_id: "srp/topicless_name".into(),
            message: format!("module name `{}` says nothing about its content", w.module),
            severity: Severity::Low,
            suppressed: w.suppressed,
        },
        kind: SrpFindingKind::TopiclessName,
        details: SrpFindingDetails::TopiclessName {
            module: w.module.clone(),
        },
    }
}

/// A check of one method names it as the analysis does (`B::q`), found by
/// where its name stands, in its message and its item too; a check of a
/// trait or a type names no function.
fn project_structural(w: &StructuralWarning, names: &FunctionNames) -> SrpFinding {
    let named = |column| names.of(&FunctionPlace::new(&w.file, w.line, column), &w.name);
    let function = w.function_column.map(named);
    let item_name = function.clone().unwrap_or_else(|| w.name.clone());
    let p = super::structural_shared::structural_pieces(w, &item_name, DIM);
    SrpFinding {
        common: p.common,
        kind: SrpFindingKind::Structural,
        details: SrpFindingDetails::Structural {
            item_name,
            code: p.code,
            detail: p.detail,
        },
        function,
    }
}
