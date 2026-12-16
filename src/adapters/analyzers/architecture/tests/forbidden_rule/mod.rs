//! Unit tests for the Forbidden rule.
//!
//! Covers the four axes of `[[architecture.forbidden]]`:
//!   1. `from` glob filters which files are subject to the rule.
//!   2. `to` glob matches candidate target paths derived from imports.
//!   3. `except` escape hatch suppresses hits for whitelisted targets.
//!   4. Multiple rules evaluated independently; external-crate imports are
//!      not affected (no path-like target).

pub(super) use crate::adapters::analyzers::architecture::forbidden_rule::{
    check_forbidden_rules, CompiledForbiddenRule,
};
pub(super) use crate::adapters::analyzers::architecture::{MatchLocation, ViolationKind};
pub(super) use globset::{Glob, GlobMatcher, GlobSet, GlobSetBuilder};

// ── helpers ────────────────────────────────────────────────────────────

pub(super) fn matcher(pattern: &str) -> GlobMatcher {
    Glob::new(pattern).expect("valid glob").compile_matcher()
}

pub(super) fn globset(patterns: &[&str]) -> GlobSet {
    let mut b = GlobSetBuilder::new();
    for p in patterns {
        b.add(Glob::new(p).expect("valid glob"));
    }
    b.build().expect("valid glob set")
}

pub(super) fn parse_file(src: &str) -> syn::File {
    syn::parse_str(src).expect("test fixture must parse")
}

pub(super) struct Fixture {
    parsed: Vec<(String, syn::File)>,
}

impl Fixture {
    pub(super) fn new(files: &[(&str, &str)]) -> Self {
        Self {
            parsed: files
                .iter()
                .map(|(p, s)| (p.to_string(), parse_file(s)))
                .collect(),
        }
    }

    pub(super) fn refs(&self) -> Vec<(String, &syn::File)> {
        self.parsed.iter().map(|(p, f)| (p.clone(), f)).collect()
    }
}

pub(super) fn rule(from: &str, to: &str, reason: &str) -> CompiledForbiddenRule {
    CompiledForbiddenRule {
        from: matcher(from),
        to: matcher(to),
        except: globset(&[]),
        reason: reason.to_string(),
    }
}

pub(super) fn rule_with_except(
    from: &str,
    to: &str,
    except: &[&str],
    reason: &str,
) -> CompiledForbiddenRule {
    CompiledForbiddenRule {
        from: matcher(from),
        to: matcher(to),
        except: globset(except),
        reason: reason.to_string(),
    }
}

pub(super) fn run(fx: &Fixture, rules: &[CompiledForbiddenRule]) -> Vec<MatchLocation> {
    let refs = fx.refs();
    check_forbidden_rules(&refs, rules)
}

pub(super) fn hits_for(files: &[(&str, &str)], rule: CompiledForbiddenRule) -> Vec<MatchLocation> {
    run(&Fixture::new(files), &[rule])
}

pub(super) use super::assert_single_forbidden_edge;

mod path_helpers;
mod relative_imports;
mod rule_evaluation;
