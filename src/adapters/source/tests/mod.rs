#[cfg(unix)]
mod cargo_links;
mod cargo_metadata;
mod cargo_placement;
mod filesystem;
mod marker_spots;
mod markers;
mod scip;
pub(crate) mod scip_bytes;
mod scip_dates_cargo;
mod scip_fit;
mod scip_stamp;
mod scip_stamp_files;
mod scip_stamp_sources;
mod scip_stamp_trust;
mod scip_stamp_writing;
mod watch;
