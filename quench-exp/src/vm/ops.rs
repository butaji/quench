//! The handlers, one per opcode, printed by `qc_ops!` from their Block definitions in qc/ops/*.qc
//! (the one home of each op's meaning) over the prims of `prim`. Also printed from there:
//! `handler(op)` (the dispatch table's entries), `operands(op)` (each cell's layout) and `PRIMS`.
//! The paths the Blocks name resolve here.

use super::Vm;
use super::arith::{Arith, Order, raw_eq};
use super::code::{Field, I, Operands, words};
use super::prim::{self, at, reg, set};
use super::run::{Handler, Status, dispatch};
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

qc_macro::qc_ops!(
    "qc/ops/prims.qc",
    "qc/ops/data.qc",
    "qc/ops/math.qc",
    "qc/ops/cmp.qc",
    "qc/ops/table.qc",
    "qc/ops/call.qc",
    "qc/ops/loops.qc"
);
