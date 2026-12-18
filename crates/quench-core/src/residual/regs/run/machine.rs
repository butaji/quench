//! The loop's machine registers: the next instruction and the running frame, as raw pointers that
//! stay in CPU registers across instructions. `Cursor` is the loop's state in memory; it is written
//! back (`sync`) only before an operation that reads it or changes the frame (calls, returns,
//! escapes, faults), and the registers are reloaded (`load`) after one that changes it.
//!
//! The stack does not move under the registers: only a frame change grows it, and every frame
//! change reloads them.

use super::super::{Ins, Opnd, Reg};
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

    /// Writes the program counter back to the cursor.
    #[inline(always)]
    pub(super) fn sync(&self, cur: &mut Cursor) {
        cur.pc = self.at();
    }

    /// The index of the next instruction.
    #[inline(always)]
    pub(super) fn at(&self) -> usize {
        // SAFETY: `pc` and `ins0` point into the same instruction array.
        unsafe { self.pc.offset_from(self.ins0) as usize }
    }

    /// The next instruction; the counter moves past it.
    #[inline(always)]
    pub(super) fn fetch(&mut self) -> Ins {
        // SAFETY: the counter only falls through from a non-terminal instruction or jumps to a
        // target, and `Code::in_range` checked both stay in the code.
        unsafe {
            let ins = *self.pc;
            self.pc = self.pc.add(1);
            ins
        }
    }

    #[inline(always)]
    pub(super) fn goto(&mut self, to: u32) {
        // SAFETY: a jump target is an instruction index (`Code::in_range`).
        self.pc = unsafe { self.ins0.add(to as usize) };
    }

    #[inline(always)]
    pub(super) fn get(&self, o: Opnd) -> Boxed {
        // SAFETY: the code names only slots of its frame (`Code::in_range`).
        unsafe { *self.fp.add(usize::from(o)) }
    }

    #[inline(always)]
    pub(super) fn set(&self, d: Reg, v: Boxed) {
        // SAFETY: as `get`.
        unsafe { *self.fp.add(usize::from(d)) = v }
    }
}
