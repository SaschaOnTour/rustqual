//! Source-adapter sub-modules: how rustqual reads the world.
//!
//! `filesystem` walks the project tree and parses files; `watch` subscribes
//! to filesystem events for long-running re-analysis. These are the only
//! two ways the project currently acquires a working set of `syn::File`
//! values — everything else is derived from that input. `markers` collects
//! the `// qual:…` annotations in it. `scip` reads what rust-analyzer knows
//! about the names in it, if the user hands that over, and `protobuf` is the
//! format that comes in.

pub mod cargo_metadata;
pub mod coverage_file;
pub mod filesystem;
mod literal_spans;
mod marker_spots;
pub mod markers;
mod protobuf;
pub mod scip;
mod scip_covered;
mod scip_dates;
pub mod scip_inputs;
mod scip_stamp;
mod scip_workspace;
pub mod watch;

#[cfg(test)]
pub(crate) mod tests;
