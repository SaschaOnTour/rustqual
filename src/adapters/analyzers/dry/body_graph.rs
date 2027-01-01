//! The call graph TQ-003 follows and what each test uses, from the bodies
//! the walk kept (`body_uses`): what the imports imply resolved per body.

use std::collections::{HashMap, HashSet};

use super::body_uses::{CallGraph, TestUses, BODY};
use super::call_kinds::{carry, key};
use super::function_uses::FunctionUses;
use super::implicit_uses::type_node;
use crate::adapters::shared::fragment_match::SUBSTITUTE;

impl FunctionUses {
    /// What each body uses, with what the imports imply resolved — the original
    /// behind an alias, the enum behind an imported variant: the call graph,
    /// and each test on its own.
    /// Operation: a walk along the implications per body.
    pub(super) fn by_body(&mut self) -> (CallGraph, Vec<TestUses>) {
        let implied = self.calls.uses.implications(&self.declared.enums);
        let mut behind: HashMap<String, Vec<String>> = HashMap::new();
        for (name, implied) in implied.production.into_iter().chain(implied.tests) {
            behind.entry(name).or_default().push(implied);
        }
        let node_of = |name: &String| type_node(name);
        // What stands for a metavariable is nothing's name: one macro's `fn $n`
        // is not the `$f` another one calls.
        let is_real = |name: &String| !name.contains(SUBSTITUTE);
        let mut graph = CallGraph::new();
        let mut tests = Vec::new();
        let renames: Vec<(String, String)> = behind
            .iter()
            .flat_map(|(name, implied)| implied.iter().map(move |i| (name.clone(), i.clone())))
            .collect();
        let renames: Vec<&(String, String)> = renames.iter().collect();
        for (at, mut body) in std::mem::take(&mut self.bodies).into_iter().enumerate() {
            let named = body.heads.iter().chain(&body.types);
            let mut open: Vec<&String> = named.chain(&body.leads).collect();
            let mut reached = HashSet::new();
            while let Some(name) = open.pop() {
                let next = behind.get(name).into_iter().flatten();
                open.extend(next.filter(|name| reached.insert(*name)));
            }
            // Called as an alias, the original is called the same way.
            carry(&mut body.kinds, &renames);
            let mut functions = body.functions;
            functions.extend(reached.into_iter().cloned());
            // `R` and `R(1)` build a type and stand where a function would.
            let built = functions
                .iter()
                .filter(|n| n.starts_with(char::is_uppercase));
            let types = body.types.iter().chain(built);
            let mut leads: HashSet<String> = types.map(node_of).collect();
            leads.extend(body.leads);
            let node = format!("{BODY}{at}");
            for owner in body.owners.into_iter().filter(is_real) {
                graph.entry(owner).or_default().push(node.clone());
            }
            let keyed = functions.iter().map(|name| key(name, &body.kinds));
            let uses = keyed.chain(leads);
            graph.insert(node, uses.filter(is_real).collect());
            tests.extend(body.test.map(|site| TestUses {
                file: site.file,
                line: site.line,
                column: site.column,
                name: site.name,
                functions,
                types: body.types,
            }));
        }
        (graph, tests)
    }
}
