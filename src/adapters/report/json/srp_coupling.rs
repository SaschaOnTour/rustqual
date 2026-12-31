//! Atomic per-section builders for SRP and Coupling, plus structural
//! warnings folding. Each builder takes only what it needs from typed
//! Findings/Data so the JsonReporter trait methods can compose them.

use super::super::json_types::{
    JsonCouplingBreach, JsonCouplingModule, JsonModuleSrpWarning, JsonNameSrpWarning,
    JsonParamSrpWarning, JsonSdpViolation, JsonSrpCluster, JsonSrpWarning, JsonStructuralWarning,
};
use crate::domain::analysis_data::ModuleCouplingRecord;
use crate::domain::findings::{
    CouplingBreach, CouplingFinding, CouplingFindingDetails, CouplingLimit, ResponsibilityCluster,
    SrpFinding, SrpFindingDetails, SrpFindingKind,
};

pub(super) fn build_coupling_modules(modules: &[ModuleCouplingRecord]) -> Vec<JsonCouplingModule> {
    modules
        .iter()
        .map(|m| JsonCouplingModule {
            name: m.module_name.clone(),
            afferent: m.afferent,
            efferent: m.efferent,
            instability: m.instability,
            breaches: m.breaches.iter().map(json_breach).collect(),
        })
        .collect()
}

fn json_breach(b: &CouplingBreach) -> JsonCouplingBreach {
    let limit = match b.limit {
        CouplingLimit::Instability => "instability",
        CouplingLimit::FanIn => "fan_in",
        CouplingLimit::FanOut => "fan_out",
    };
    JsonCouplingBreach {
        limit,
        value: b.value,
        max: b.max,
    }
}

pub(super) fn build_cycles(findings: &[CouplingFinding]) -> Vec<Vec<String>> {
    findings
        .iter()
        .filter_map(|f| match &f.details {
            CouplingFindingDetails::Cycle { modules } => Some(modules.clone()),
            _ => None,
        })
        .collect()
}

pub(super) fn build_sdp_violations(findings: &[CouplingFinding]) -> Vec<JsonSdpViolation> {
    findings
        .iter()
        .filter(|f| !f.common.suppressed)
        .filter_map(|f| match &f.details {
            CouplingFindingDetails::SdpViolation {
                from_module,
                to_module,
                from_instability,
                to_instability,
            } => Some(JsonSdpViolation {
                from_module: from_module.clone(),
                to_module: to_module.clone(),
                from_instability: *from_instability,
                to_instability: *to_instability,
            }),
            _ => None,
        })
        .collect()
}

/// The SRP findings of the json output, one list per kind.
#[derive(Default)]
pub(super) struct SrpLists {
    pub(super) structs: Vec<JsonSrpWarning>,
    pub(super) modules: Vec<JsonModuleSrpWarning>,
    pub(super) params: Vec<JsonParamSrpWarning>,
    pub(super) names: Vec<JsonNameSrpWarning>,
}

pub(super) fn build_srp_lists(findings: &[SrpFinding]) -> SrpLists {
    let mut lists = SrpLists::default();
    findings
        .iter()
        .filter(|f| !f.common.suppressed)
        .for_each(|f| collect_srp_into(f, &mut lists));
    lists
}

/// Trivial: one field each.
fn json_cluster(c: &ResponsibilityCluster) -> JsonSrpCluster {
    JsonSrpCluster {
        methods: c.methods.clone(),
        fields: c.fields.clone(),
    }
}

fn collect_srp_into(f: &SrpFinding, lists: &mut SrpLists) {
    match (&f.kind, &f.details) {
        (
            SrpFindingKind::StructCohesion,
            SrpFindingDetails::StructCohesion {
                struct_name,
                lcom4,
                field_count,
                method_count,
                fan_out,
                composite_score,
                clusters,
            },
        ) => lists.structs.push(JsonSrpWarning {
            struct_name: struct_name.clone(),
            file: f.common.file.clone(),
            line: f.common.line,
            lcom4: *lcom4,
            field_count: *field_count,
            method_count: *method_count,
            fan_out: *fan_out,
            composite_score: *composite_score,
            clusters: clusters.iter().map(json_cluster).collect(),
        }),
        (
            SrpFindingKind::ModuleLength,
            SrpFindingDetails::ModuleLength {
                module,
                production_lines,
                length_limit: _,
                independent_clusters,
                cluster_names,
                length_score,
            },
        ) => lists.modules.push(JsonModuleSrpWarning {
            module: module.clone(),
            file: f.common.file.clone(),
            production_lines: *production_lines,
            length_score: *length_score,
            independent_clusters: *independent_clusters,
            cluster_names: cluster_names.clone(),
        }),
        _ => collect_param_and_name_into(f, lists),
    }
}

/// The parameter-count and module-name arms, split out so
/// `collect_srp_into` stays within the function-length cap.
/// Operation: match dispatch into the matching list.
fn collect_param_and_name_into(f: &SrpFinding, lists: &mut SrpLists) {
    match (&f.kind, &f.details) {
        (
            SrpFindingKind::ParameterCount,
            SrpFindingDetails::ParameterCount {
                function_name,
                parameter_count,
            },
        ) => lists.params.push(JsonParamSrpWarning {
            function_name: function_name.clone(),
            file: f.common.file.clone(),
            line: f.common.line,
            column: f.common.shown_column(),
            parameter_count: *parameter_count,
        }),
        (SrpFindingKind::TopiclessName, SrpFindingDetails::TopiclessName { module }) => {
            lists.names.push(JsonNameSrpWarning {
                module: module.clone(),
                file: f.common.file.clone(),
            })
        }
        _ => {}
    }
}

pub(super) fn build_structural(
    srp_findings: &[SrpFinding],
    coupling_findings: &[CouplingFinding],
) -> Vec<JsonStructuralWarning> {
    let srp_rows = srp_findings
        .iter()
        .filter(|f| !f.common.suppressed)
        .filter_map(|f| {
            if let SrpFindingDetails::Structural {
                item_name,
                code,
                detail,
            } = &f.details
            {
                Some(make_row(&f.common, item_name, code, detail, "srp"))
            } else {
                None
            }
        });
    let coupling_rows = coupling_findings
        .iter()
        .filter(|f| !f.common.suppressed)
        .filter_map(|f| {
            if let CouplingFindingDetails::Structural {
                item_name,
                code,
                detail,
            } = &f.details
            {
                Some(make_row(&f.common, item_name, code, detail, "coupling"))
            } else {
                None
            }
        });
    srp_rows.chain(coupling_rows).collect()
}

fn make_row(
    common: &crate::domain::Finding,
    item_name: &str,
    code: &str,
    detail: &str,
    dim: &str,
) -> JsonStructuralWarning {
    JsonStructuralWarning {
        file: common.file.clone(),
        line: common.line,
        column: common.shown_column(),
        name: item_name.to_string(),
        code: code.to_string(),
        detail: detail.to_string(),
        dimension: dim.to_string(),
    }
}
