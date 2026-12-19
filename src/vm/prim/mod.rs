//! The primitive blocks: the cell-level leaves every instruction Block (qc/ops/*.qc) is composed
//! of. Each is a guard or an action over operand values that stays in registers; a guard's failure
//! (`None` / `false`) takes the composing Block's other branch, which ends in the exact runtime
//! fallback (`(rt ...)`: `Vm::arith`, `Vm::index`, metamethods). qc/ops/prims.qc lists each once,
//! with its kind and fast-path cost (`ops::PRIMS`).

mod call;
mod data;
mod entry;
mod loops;
mod table;
mod value;

pub(crate) use call::*;
pub(crate) use table::*;
pub(crate) use value::*;

use crate::value::Value;

// The primitives with a body in qc/ops/prims.qc: their Rust functions, printed from it.
qc_macro::qc_prims!();

/// Register `i` of the frame at `base`.
#[inline(always)]
pub(crate) fn reg(base: *mut Value, i: usize) -> Value {
    // SAFETY: the compiler names only registers of the frame (`Proto::regs`).
    unsafe { *base.add(i) }
}

#[inline(always)]
pub(crate) fn set(base: *mut Value, i: usize, v: Value) {
    // SAFETY: as `reg`.
    unsafe { *base.add(i) = v }
}

/// The address of register `i`.
#[inline(always)]
pub(crate) fn at(base: *mut Value, i: usize) -> *mut Value {
    // SAFETY: as `reg`.
    unsafe { base.add(i) }
}
