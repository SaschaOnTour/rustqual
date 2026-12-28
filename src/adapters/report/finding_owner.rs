//! Which function a finding is about, as the one-line formats name it. A
//! finding that knows its function says so; only for the others is the
//! function at its line taken, since two functions can share a line.

use crate::domain::analysis_data::FunctionRecord;
use crate::domain::findings::{
    CouplingFinding, CouplingFindingDetails, DryFinding, DryFindingDetails, SrpFinding,
    SrpFindingDetails, TqFinding,
};

/// The functions a finding's owner is looked up in.
pub(crate) struct Owners<'a> {
    functions: &'a [FunctionRecord],
}

impl<'a> Owners<'a> {
    pub(crate) fn new(functions: &'a [FunctionRecord]) -> Self {
        Self { functions }
    }

    /// The function at `file:line`: if the finding names its item, the one
    /// of that name, none if no function or several have it (the item is a
    /// type, or the name does not say which); else the first by name, the
    /// same in every order.
    /// Operation: filtering and choosing.
    fn at(&self, file: &str, line: usize, name: Option<&str>) -> String {
        let mut found: Vec<&str> = self
            .functions
            .iter()
            .filter(|f| f.file == file && f.line == line)
            .filter(|f| name.is_none_or(|n| f.name == n || f.qualified_name == n))
            .map(|f| f.qualified_name.as_str())
            .collect();
        found.sort_unstable();
        found.dedup();
        match (name, found.as_slice()) {
            (Some(_), [one]) | (None, [one, ..]) => one.to_string(),
            _ => String::new(),
        }
    }

    /// A dead function names itself, a duplicate the participant it stands
    /// at, a dead type, constant or field no function; the others are looked
    /// up at their line.
    /// Operation: dispatch on the details.
    pub(crate) fn of_dry(&self, f: &DryFinding) -> String {
        let named = match &f.details {
            DryFindingDetails::DeadCode { qualified_name, .. } => Some(qualified_name.as_str()),
            DryFindingDetails::DeadType { .. } => return String::new(),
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
    /// arguments if only one does, else the only one, else none: then its
    /// own spelling.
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
        // One method twice on its line, under two `cfg`s, is one name.
        let names = |keep: &dyn Fn(&FunctionRecord) -> bool| {
            let mut found: Vec<&str> = candidates
                .iter()
                .filter(|f| keep(f))
                .map(|f| f.qualified_name.as_str())
                .collect();
            found.sort_unstable();
            found.dedup();
            found
        };
        let exact = names(&|f| unqualified(f) == named);
        let all = names(&|_| true);
        match (exact.as_slice(), all.as_slice()) {
            ([one], _) | ([], [one]) => one.to_string(),
            _ => named.to_string(),
        }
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

    /// A test-quality finding keeps its function's bare name (`q`); it is
    /// shown as the analysis names it (`B::q`), as a dead function is.
    /// Integration: delegates to the spelling.
    pub(crate) fn of_tq(&self, f: &TqFinding) -> String {
        self.spelled(&f.common.file, f.common.line, &f.function_name)
    }
}
