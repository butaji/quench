//! The object record's state: its brand, structured-serialization policy, boxed and stack data, and its constant marks.

use quench_rows::ShapeId;

use super::*;
use crate::bitset::BitSet;
use crate::heap::mutation::Integrity;
use quench_edge::ShapeId;
mod identity;
mod roots;
mod value_keys;
mod prototype;
mod shape;
mod access;
mod arguments;
mod elements;
mod host;

