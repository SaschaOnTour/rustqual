//! `cfg` conditions as formulas over their atoms.
//!
//! `test` is one atom, every other predicate one atom keyed by its text
//! (`feature = "x"`, `unix` as `target_family = "unix"`, `version("1.80")`).
//! Questions about a condition (can it hold, can it fail) are answered by
//! trying every assignment of the atoms that occur, so conditions that are
//! linked are read together: `cfg(feature = "x")` and `cfg_attr(feature =
//! "x", allow(dead_code))` hold in the same builds, `cfg_attr(not(x), test)`
//! and `cfg_attr(x, test)` together in all of them. Above `MOST_ATOMS` atoms
//! only `test` is tried and the others are open, which can only make a
//! condition look satisfiable where it is not: never the other way.
//!
//! `doc` and `doctest` hold in no compiled build (rustdoc's), so code behind
//! them is present in none.

use std::collections::BTreeSet;

use syn::ext::IdentExt;
use syn::parse::ParseStream;
use syn::punctuated::Punctuated;
use syn::Token;

/// The atoms tried together at most: 4,096 assignments.
const MOST_ATOMS: usize = 12;

/// The keys a target has one value of: two of their atoms never hold
/// together (`target_os = "linux"` and `target_os = "windows"`). Kept
/// narrow on purpose: a key wrongly taken as single-valued would make a
/// condition look impossible, and code behind it would be dropped.
/// `target_family` is not one (`wasm32-unknown-emscripten` is `unix` and
/// `wasm`), nor `feature`.
const SINGLE_VALUED: [&str; 7] = [
    "target_arch",
    "target_os",
    "target_env",
    "target_vendor",
    "target_pointer_width",
    "target_endian",
    "panic",
];

/// The atom `test`.
pub(crate) const TEST: &str = "test";

/// A `cfg` condition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Formula {
    True,
    False,
    Atom(String),
    Not(Box<Formula>),
    All(Vec<Formula>),
    Any(Vec<Formula>),
}

impl Formula {
    /// The atom `name`.
    /// Trivial: construction.
    pub(crate) fn atom(name: &str) -> Self {
        Self::Atom(name.to_string())
    }

    /// Both; `True` and `False` folded away.
    /// Operation: folding, no own calls.
    pub(crate) fn and(self, other: Formula) -> Self {
        match (self, other) {
            (Self::False, _) | (_, Self::False) => Self::False,
            (Self::True, f) | (f, Self::True) => f,
            (Self::All(mut a), Self::All(b)) => {
                a.extend(b);
                Self::All(a)
            }
            (Self::All(mut a), f) | (f, Self::All(mut a)) => {
                a.push(f);
                Self::All(a)
            }
            (a, b) => Self::All(vec![a, b]),
        }
    }

    /// Either; `True` and `False` folded away.
    /// Operation: folding, no own calls.
    pub(crate) fn or(self, other: Formula) -> Self {
        match (self, other) {
            (Self::True, _) | (_, Self::True) => Self::True,
            (Self::False, f) | (f, Self::False) => f,
            (a, b) => Self::Any(vec![a, b]),
        }
    }

    /// The negation; `True` and `False` folded away.
    /// Operation: folding, no own calls.
    #[allow(clippy::should_implement_trait)]
    pub(crate) fn not(self) -> Self {
        match self {
            Self::True => Self::False,
            Self::False => Self::True,
            Self::Not(inner) => *inner,
            f => Self::Not(Box::new(f)),
        }
    }

    /// Whether some build satisfies it.
    /// Integration: delegation.
    pub(crate) fn can_hold(&self) -> bool {
        satisfiable(self)
    }

    /// Whether no build satisfies it.
    /// Trivial: negation.
    pub(crate) fn never_holds(&self) -> bool {
        !self.can_hold()
    }
}

/// What a formula is under an assignment, as far as it is known.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Truth {
    Holds,
    Fails,
    Open,
}

/// Whether some assignment of the atoms satisfies `formula`: every one
/// tried, or, above `MOST_ATOMS`, `test` tried and the others open.
/// Operation: enumeration over the assignments, own calls in closures.
fn satisfiable(formula: &Formula) -> bool {
    // Most conditions are decided with every atom open (`True`, `all()`).
    match evaluate(formula, &|_| Truth::Open) {
        Truth::Holds => return true,
        Truth::Fails => return false,
        Truth::Open => {}
    }
    let mut atoms = BTreeSet::new();
    collect_atoms(formula, &mut atoms);
    let atoms: Vec<&str> = atoms.into_iter().collect();
    if atoms.len() > MOST_ATOMS {
        let with = |test: bool| evaluate(formula, &|atom| open_but_test(atom, test));
        return [true, false]
            .into_iter()
            .any(|test| with(test) != Truth::Fails);
    }
    let allowed = |set: u32| exclusive_keys_hold(&atoms, set);
    let holds = |set: u32| {
        let value = |atom: &str| {
            let at = atoms.iter().position(|a| *a == atom);
            at.map_or(Truth::Open, |at| truth(set & (1 << at) != 0))
        };
        evaluate(formula, &value) == Truth::Holds
    };
    (0..1u32 << atoms.len())
        .filter(|set| allowed(*set))
        .any(holds)
}

/// `test` as given, every other atom open.
/// Operation: comparison.
fn open_but_test(atom: &str, test: bool) -> Truth {
    match atom == TEST {
        true => truth(test),
        false => Truth::Open,
    }
}

/// Operation: conversion.
fn truth(value: bool) -> Truth {
    match value {
        true => Truth::Holds,
        false => Truth::Fails,
    }
}

/// Whether the atoms set in `set` give each single-valued key one value at
/// most.
/// Operation: counting per key, no own calls.
fn exclusive_keys_hold(atoms: &[&str], set: u32) -> bool {
    let chosen = atoms
        .iter()
        .enumerate()
        .filter(|(at, _)| set & (1 << at) != 0);
    let keys: Vec<&str> = chosen
        .filter_map(|(_, atom)| atom.split_once('=').map(|(key, _)| key))
        .filter(|key| SINGLE_VALUED.contains(key))
        .collect();
    let distinct: BTreeSet<&&str> = keys.iter().collect();
    distinct.len() == keys.len()
}

// qual:recursive
/// Operation: recursive walk, no own calls but itself.
fn collect_atoms<'a>(formula: &'a Formula, atoms: &mut BTreeSet<&'a str>) {
    match formula {
        Formula::Atom(name) => {
            atoms.insert(name);
        }
        Formula::Not(inner) => collect_atoms(inner, atoms),
        Formula::All(parts) | Formula::Any(parts) => {
            parts.iter().for_each(|part| collect_atoms(part, atoms))
        }
        Formula::True | Formula::False => {}
    }
}

// qual:recursive
/// Kleene's three-valued logic over the atoms' truths.
/// Operation: recursive evaluation.
fn evaluate(formula: &Formula, value: &dyn Fn(&str) -> Truth) -> Truth {
    match formula {
        Formula::True => Truth::Holds,
        Formula::False => Truth::Fails,
        Formula::Atom(name) => value(name),
        Formula::Not(inner) => match evaluate(inner, value) {
            Truth::Holds => Truth::Fails,
            Truth::Fails => Truth::Holds,
            Truth::Open => Truth::Open,
        },
        Formula::All(parts) => parts.iter().fold(Truth::Holds, |found, part| {
            match (found, evaluate(part, value)) {
                (Truth::Fails, _) | (_, Truth::Fails) => Truth::Fails,
                (Truth::Open, _) | (_, Truth::Open) => Truth::Open,
                _ => Truth::Holds,
            }
        }),
        Formula::Any(parts) => parts.iter().fold(Truth::Fails, |found, part| {
            match (found, evaluate(part, value)) {
                (Truth::Holds, _) | (_, Truth::Holds) => Truth::Holds,
                (Truth::Open, _) | (_, Truth::Open) => Truth::Open,
                _ => Truth::Fails,
            }
        }),
    }
}

/// A whole `cfg` condition, a trailing comma allowed.
/// Operation: one predicate, then the end.
pub(crate) fn condition(input: ParseStream<'_>) -> syn::Result<Formula> {
    let found = predicate(input)?;
    input.parse::<Option<Token![,]>>()?;
    Ok(found)
}

/// The atom a condition stands for where it cannot be read: an open
/// condition of its own, the same text the same atom.
/// Operation: formatting.
pub(crate) fn unreadable(tokens: &proc_macro2::TokenStream) -> Formula {
    Formula::Atom(format!("?{tokens}"))
}

// qual:recursive
/// One predicate of a condition: `test`, `key = "value"`, `true`/`false`,
/// `all(…)`, `any(…)`, `not(…)`, any other name or call an atom; raw names
/// are their plain ones.
/// Operation: sequential parse, the operands by recursion.
pub(crate) fn predicate(input: ParseStream<'_>) -> syn::Result<Formula> {
    if let Some(literal) = input.parse::<Option<syn::LitBool>>()? {
        return Ok(match literal.value {
            true => Formula::True,
            false => Formula::False,
        });
    }
    let name = input.call(syn::Ident::parse_any)?.unraw().to_string();
    if input.parse::<Option<Token![=]>>()?.is_some() {
        let value = match input.parse::<syn::Lit>()? {
            syn::Lit::Str(text) => text.value(),
            other => quote::ToTokens::to_token_stream(&other).to_string(),
        };
        return Ok(Formula::Atom(format!("{name}={value:?}")));
    }
    if !input.peek(syn::token::Paren) {
        return Ok(match name.as_str() {
            "doc" | "doctest" => Formula::False,
            "unix" | "windows" => Formula::Atom(format!("target_family={name:?}")),
            _ => Formula::Atom(name),
        });
    }
    let content;
    syn::parenthesized!(content in input);
    if !matches!(name.as_str(), "all" | "any" | "not") {
        // `version("1.80")`, `accessible(::a::b)`: arguments of their own.
        let arguments = content.parse::<proc_macro2::TokenStream>()?;
        return Ok(Formula::Atom(format!("{name}({arguments})")));
    }
    let operands = Punctuated::<Formula, Token![,]>::parse_terminated_with(&content, predicate)?;
    let mut operands = operands.into_iter();
    Ok(match name.as_str() {
        "all" => operands.fold(Formula::True, Formula::and),
        "any" => operands.fold(Formula::False, Formula::or),
        _ => match (operands.next(), operands.next()) {
            (Some(one), None) => one.not(),
            _ => Formula::Atom(format!("not(…)?{}", name.len())),
        },
    })
}
