//! What keeps a declaration alive: who refers to it, and whether
//! anything reaches *them*. Cycles live here — the case a flat "is this
//! name mentioned" set cannot decide.

mod cycles;
mod impl_owners;
mod qualified_bindings;
mod variant_imports;

use super::{detect, detect_files, names};
use crate::adapters::analyzers::dry::dead_types::*;
