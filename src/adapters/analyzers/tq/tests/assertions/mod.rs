//! TQ-001: assertion-free tests, split by topic. Shared helpers live here and
//! reach the sub-modules via `use super::*`.

mod detection;
mod panic_oracles;
mod recognised_macros;

use crate::adapters::analyzers::tq::assertions::*;
use crate::adapters::analyzers::tq::TqWarning;

fn parse_and_detect(source: &str) -> Vec<TqWarning> {
    parse_and_detect_with_extras(source, &[])
}

fn parse_and_detect_with_extras(source: &str, extras: &[String]) -> Vec<TqWarning> {
    let syntax = syn::parse_file(source).expect("test source");
    let parsed = vec![("test.rs".to_string(), source.to_string(), syntax)];
    detect_assertion_free_tests(&parsed, extras)
}
