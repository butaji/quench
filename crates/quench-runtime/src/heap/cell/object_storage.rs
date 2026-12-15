//! The object record's property storage: its extras, inline values, and the arena storage its values live in.

use super::*;
use crate::heap::side_arena::NO_PART;
use crate::typed_ir::Referent;
use quench_edge::ShapeId;
use quench_edge::{Proven, SlotClass};
#[cfg(test)]
use quench_edge::class_of;

mod release;
pub(crate) use release::release_extras_record;
mod extras;
mod inline;
mod construct;
mod append;
mod payload;
mod exact;
mod replace;

