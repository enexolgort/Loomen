//! More mesh operators. They live below `mesh` (see mesh_extra/) to share its private helpers.
use super::*;

pub fn register(v: &mut Vec<OpDef>) { super::mesh::extra::register(v); }
