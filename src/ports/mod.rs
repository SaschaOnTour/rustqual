//! Interfaces between the Application layer and Adapter implementations.
//!
//! Ports are the contract rustqual's use-cases program against. Each port
//! is a trait with typed error-enums and (where meaningful) object-safe
//! dispatch so that implementations can be swapped — real filesystem vs.
//! fake in tests, TOML config vs. environment variables, and so on.
//!
//! Ports in this module:
//! - [`reporter::Reporter`] — emits findings as human or machine output
//! - [`dimension_analyzer::DimensionAnalyzer`] — produces `Finding`s for one
//!   dimension (added in Phase 5 alongside the Application layer).

pub mod dimension_analyzer;
pub mod reporter;

pub use dimension_analyzer::{AnalysisContext, DimensionAnalyzer, ParsedFile};
pub use reporter::Reporter;

#[cfg(test)]
mod tests;
