//! The handlers, one per opcode (`run::handler` maps each op to its handler). A handler reads its
//! cell in place (`code::I`); its fast path stays in registers and makes no call; anything else
//! tail-calls a cold handler (`step!`), which records the frame's position first.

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

impl Vm {
    /// Records that the running frame resumes at `next` (for errors and calls).
    #[inline(always)]
    pub(crate) fn save(&mut self, next: *const u64) {
        // SAFETY: the running frame is live.
        unsafe { (*self.ci).pc = next }
    }
}

/// Defines the handler of `$op`: `|vm, pc, base, i| body`, with `i` its cell. Inside, `OP` is the
/// op and `NEXT` its cell's size, so `next!` steps by a constant.
macro_rules! handler {
    ($name:ident, $op:ident, |$vm:ident, $pc:ident, $base:ident, $i:ident| $body:block) => {
        #[allow(unused_variables)]
        pub(crate) extern "rust-preserve-none" fn $name(
            $vm: &mut $crate::vm::Vm,
            $pc: *const u64,
            $base: *mut $crate::value::Value,
        ) -> $crate::vm::run::Status {
            #[allow(dead_code)]
            const OP: $crate::op::Op = $crate::op::Op::$op;
            #[allow(dead_code)]
            const NEXT: usize = $crate::vm::code::words(OP);
            let $i = $crate::vm::code::I($pc);
            $body
        }
    };
}
pub(crate) use handler;

/// The cell after this one.
macro_rules! after {
    ($pc:ident) => {
        // SAFETY: a cell that falls through is not the last of its code.
        unsafe { $pc.add(NEXT) }
    };
}
pub(crate) use after;

/// Continues at the next cell.
macro_rules! next {
    ($vm:ident, $pc:ident, $base:ident) => {
        $crate::vm::run::dispatch!($vm, $crate::vm::ops::after!($pc), $base)
    };
}
pub(crate) use next;

/// Leaves the fast path: tail-calls a cold handler that runs `$e` (Ok: done; Err: raise) and
/// continues at the next cell. `$e` may use only the handler's arguments and `$i`, so the fast
/// path makes no call (and needs no stack frame).
macro_rules! step {
    ($vm:ident, $pc:ident, $base:ident, $i:ident => $e:expr) => {{
        #[cold]
        #[inline(never)]
        #[allow(unused_variables)]
        extern "rust-preserve-none" fn slow($vm: &mut $crate::vm::Vm, $pc: *const u64, $base: *mut $crate::value::Value) -> $crate::vm::run::Status {
            let $i = $crate::vm::code::I($pc);
            $vm.save($crate::vm::ops::after!($pc));
            match $e {
                Ok(()) => $crate::vm::ops::next!($vm, $pc, $base),
                Err(()) => return $crate::vm::run::Status::Error,
            }
        }
        become slow($vm, $pc, $base)
    }};
}
pub(crate) use step;
