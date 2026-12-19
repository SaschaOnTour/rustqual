//! Source-adapter sub-modules: how rustqual reads the world.
//!
//! `filesystem` walks the project tree and parses files; `watch` subscribes
//! to filesystem events for long-running re-analysis. These are the only
//! two ways the project currently acquires a working set of `syn::File`
//! values — everything else is derived from that input. `markers` collects
//! the `// qual:…` annotations in it.

pub mod filesystem;
mod literal_spans;
mod marker_spots;
pub mod markers;
pub mod watch;

#[cfg(test)]
mod tests;
