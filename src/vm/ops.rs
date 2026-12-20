//! The handlers, one per opcode: `ops_gen.rs`, printed by `qc/rust-ops.qc` from the Block definitions in
//! qc/ops/*.qc (`qx gen`; a stale file fails `cargo test`). Also printed there: `handler(op)` (the
//! dispatch table's entries), `operands(op)` (each cell's layout), `specialized` and `PRIMS`. The paths
//! the Blocks name resolve here.

use super::Vm;
use super::arith::{Arith, Order};
use super::code::{Field, I, Operands, words};
use super::prim::{self, at, reg, set};
use super::run::{Handler, Status, dispatch};
use super::site::Fact;
use crate::heap::table::Grow;
use crate::op::Op;
use crate::value::Value;

impl Vm {
    /// Records that the running frame resumes at `next` (for errors and calls).
    #[inline(always)]
    pub(crate) fn save(&mut self, next: *const u64) {
        // SAFETY: the running frame is live.
        unsafe { (*self.ci).pc = next }
    }
}

include!("ops_gen.rs");
