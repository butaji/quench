//! The object record's property storage: its extras, inline values, and the arena storage its values live in.

use quench_rows::ShapeId;

use super::*;
use crate::heap::side_arena::NO_PART;
use crate::typed_ir::Referent;
use quench_edge::ShapeId;

mod release;
mod extras;
mod inline;
mod construct;
mod append;
mod payload;
mod exact;
mod replace;

