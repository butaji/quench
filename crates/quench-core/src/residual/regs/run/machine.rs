//! The loop's machine registers: the next instruction and the running frame, as raw pointers that
//! stay in CPU registers across instructions (`threaded`). `Cursor` is the loop's state in memory;
//! it is written back only before an operation that reads it or changes the frame (calls,
//! returns, escapes, allocation), and the registers are reloaded (`load`) after one.
//!
//! The stack does not move under the registers: only a frame change grows it, and every frame
//! change reloads them.

use super::super::Ins;
use super::Cursor;
use crate::repr::word::Boxed;
use crate::residual::exec::State;

pub(super) struct Machine {
    ins0: *const Ins,
    pc: *const Ins,
    fp: *mut Boxed,
}

impl Machine {
    /// The registers of the cursor's frame and instruction. `Code::in_range` and `frame_in` hold for
    /// the cursor (checked where it was made), so every pointer below stays in its allocation.
    #[inline(always)]
    pub(super) fn load(st: &mut State, cur: &Cursor) -> Self {
        let ins0 = cur.code.ins.as_ptr();
        // SAFETY: `cur.pc` is an instruction index and `cur.base` a frame in the stack (above).
        unsafe { Self { ins0, pc: ins0.add(cur.pc), fp: st.stack.as_mut_ptr().add(cur.base) } }
    }

    #[inline(always)]
    pub(super) fn ins0(&self) -> *const Ins {
        self.ins0
    }

    #[inline(always)]
    pub(super) fn pc(&self) -> *const Ins {
        self.pc
    }

    #[inline(always)]
    pub(super) fn fp(&self) -> *mut Boxed {
        self.fp
    }
}
