//! The handlers, one per opcode (`run::handler` maps each op to its handler). A handler's fast path
//! stays in registers; anything else goes to a cold function of the VM (`Vm::save` first, so errors
//! and calls see the frame's position).

mod call;
mod cmp;
mod data;
mod loops;
mod math;
mod table;

pub(crate) use call::*;
pub(crate) use cmp::*;
pub(crate) use data::*;
pub(crate) use loops::*;
pub(crate) use math::*;
pub(crate) use table::*;

use super::Vm;
use crate::op::Ins;
use crate::value::Value;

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

#[inline(always)]
pub(crate) fn konst(k: *const Value, i: usize) -> Value {
    // SAFETY: the compiler names only constants of the function.
    unsafe { *k.add(i) }
}

/// The instruction after `pc`.
#[inline(always)]
pub(crate) fn after(pc: *const Ins) -> *const Ins {
    // SAFETY: an instruction that falls through is not the last of its code.
    unsafe { pc.add(1) }
}

/// The target of jump `i` at `pc`: d instructions from the next.
#[inline(always)]
pub(crate) fn jump(pc: *const Ins, i: Ins) -> *const Ins {
    // SAFETY: jump targets are instructions of the code.
    unsafe { pc.offset(1 + i.sd()) }
}

impl Vm {
    /// Records that the running frame is at `pc` (it resumes after it).
    #[inline(always)]
    pub(crate) fn save(&mut self, pc: *const Ins) {
        // SAFETY: the running frame is live.
        unsafe { (*self.ci).pc = after(pc) }
    }
}

/// Defines a handler: `|vm, pc, base, k, i| body`, with `i` the instruction at `pc`.
macro_rules! handler {
    ($name:ident, |$vm:ident, $pc:ident, $base:ident, $k:ident, $i:ident| $body:block) => {
        #[allow(unused_variables)]
        pub(crate) extern "rust-preserve-none" fn $name(
            $vm: &mut $crate::vm::Vm,
            $pc: *const $crate::op::Ins,
            $base: *mut $crate::value::Value,
            $k: *const $crate::value::Value,
        ) -> $crate::vm::run::Status {
            // SAFETY: `pc` is the instruction this handler was chosen for.
            let $i = unsafe { *$pc };
            $body
        }
    };
}
pub(crate) use handler;

/// Continues at the next instruction.
macro_rules! next {
    ($vm:ident, $pc:ident, $base:ident, $k:ident) => {
        $crate::vm::run::dispatch!($vm, $crate::vm::ops::after($pc), $base, $k)
    };
}
pub(crate) use next;

/// Leaves the fast path: tail-calls a cold handler that runs `$e` (Ok: done; Err: raise) and
/// continues at the next instruction. `$e` may use only the handler's arguments and `$i`, so the
/// fast path makes no call (and needs no stack frame).
macro_rules! step {
    ($vm:ident, $pc:ident, $base:ident, $k:ident, $i:ident => $e:expr) => {{
        #[cold]
        #[inline(never)]
        #[allow(unused_variables)]
        extern "rust-preserve-none" fn slow(
            $vm: &mut $crate::vm::Vm,
            $pc: *const $crate::op::Ins,
            $base: *mut $crate::value::Value,
            $k: *const $crate::value::Value,
        ) -> $crate::vm::run::Status {
            // SAFETY: the instruction of the handler that left its fast path.
            let $i = unsafe { *$pc };
            $vm.save($pc);
            match $e {
                Ok(()) => $crate::vm::ops::next!($vm, $pc, $base, $k),
                Err(()) => return $crate::vm::run::Status::Error,
            }
        }
        become slow($vm, $pc, $base, $k)
    }};
}
pub(crate) use step;
