//! Which function a finding is about, as the one-line formats name it. A
//! finding that knows its function says so; only for the others is the
//! function at its line taken, since two functions can share a line.

use crate::domain::analysis_data::FunctionRecord;
use crate::domain::findings::{
    CouplingFinding, CouplingFindingDetails, DryFinding, DryFindingDetails, SrpFinding,
    SrpFindingDetails,
};

/// The functions a finding's owner is looked up in.
pub(crate) struct Owners<'a> {
    functions: &'a [FunctionRecord],
}

impl<'a> Owners<'a> {
    pub(crate) fn new(functions: &'a [FunctionRecord]) -> Self {
        Self { functions }
    }

    /// The function at `file:line`, called `name` if the finding names its
    /// item (none if no function of that name stands there: the item is a
    /// type), else the first by name, the same in every order.
    /// Operation: filtering and choosing.
    fn at(&self, file: &str, line: usize, name: Option<&str>) -> String {
        self.functions
            .iter()
            .filter(|f| f.file == file && f.line == line)
            .filter(|f| name.is_none_or(|n| f.name == n || f.qualified_name == n))
            .map(|f| f.qualified_name.clone())
            .min()
            .unwrap_or_default()
    }

    /// A dead function names itself, a duplicate the participant it stands
    /// at; the others are looked up at their line.
    /// Operation: dispatch on the details.
    pub(crate) fn of_dry(&self, f: &DryFinding) -> String {
        let named = match &f.details {
            DryFindingDetails::DeadCode { qualified_name, .. } => Some(qualified_name.as_str()),
            _ => f.participant_name(),
        };
        match named {
            Some(named) => self.spelled(&f.common.file, f.common.line, named),
            None => self.at(&f.common.file, f.common.line, None),
        }
    }

    /// `named` as the analysis names that function, so it reads as its other
    /// findings do: the dead-code check spells `Foo<T>::alpha` as
    /// `Foo::alpha`, a trait's default method as a bare `f`. Of the functions
    /// at the line with its bare name, the one it names without generic
    /// arguments, else the only one, else none: then its own spelling.
    /// Operation: filtering and choosing.
    fn spelled(&self, file: &str, line: usize, named: &str) -> String {
        let bare = named.rsplit("::").next().unwrap_or(named);
        let candidates: Vec<&FunctionRecord> = self
            .functions
            .iter()
            .filter(|f| f.file == file && f.line == line && f.name == bare)
            .collect();
        let unqualified = |f: &FunctionRecord| match f.parent_type.as_deref() {
            Some(parent) => format!(
                "{}::{}",
                parent.split('<').next().unwrap_or(parent).trim(),
                f.name
            ),
            None => f.qualified_name.clone(),
        };
        let exact = candidates.iter().find(|f| unqualified(f) == named);
        let only = (candidates.len() == 1).then(|| candidates[0]);
        exact
            .copied()
            .or(only)
            .map_or_else(|| named.to_string(), |f| f.qualified_name.clone())
    }

    /// The function an SRP finding names; none for a finding about a whole
    /// file (it stands at its line 1); a structural one by its item.
    /// Operation: dispatch on the details.
    pub(crate) fn of_srp(&self, f: &SrpFinding) -> String {
        match &f.details {
            SrpFindingDetails::ParameterCount { function_name, .. } => function_name.clone(),
            _ if f.kind.names_a_file() => String::new(),
            SrpFindingDetails::Structural { item_name, .. } => {
                self.at(&f.common.file, f.common.line, Some(item_name))
            }
            _ => self.at(&f.common.file, f.common.line, None),
        }
    }

    /// A structural coupling finding by its item, the others at their line.
    /// Operation: dispatch on the details.
    pub(crate) fn of_coupling(&self, f: &CouplingFinding) -> String {
        let item = match &f.details {
            CouplingFindingDetails::Structural { item_name, .. } => Some(item_name.as_str()),
            _ => None,
        };
        self.at(&f.common.file, f.common.line, item)
    }
}
