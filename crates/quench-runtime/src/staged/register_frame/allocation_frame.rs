//! The allocation part of a register frame: the literal rows (`RowStep::Literal`) make their heap values
//! through it, and a frame that serves those rows implements it.

use super::super::{Allocation, Stage};
use super::Frame;
use crate::bytecode::Register;

/// A frame that makes a literal's heap values; a frame with no heap declines each, leaving the
/// instruction to the interpreter.
pub trait AllocationFrame<S: Stage>: Frame<S> {
    /// The heap value `allocation` makes, defined into `destination`; `None` where the frame
    /// has no allocator for it or the value is the general path's (a due collection).
    #[inline(always)]
    fn allocate_value(
        &mut self,
        _stage: &mut S,
        _destination: Register,
        _allocation: Allocation,
        _proof: S::Proof,
    ) -> Option<S::Word> {
        None
    }

    /// Define element `index` of the literal array `array` as `value` (`Operation::DefineElement`):
    /// the VM's definition into a fresh hole. `None` where the frame has no definer or the
    /// definition is the general path's.
    #[inline(always)]
    fn define_element(
        &mut self,
        _stage: &mut S,
        _array: S::Word,
        _index: u32,
        _value: S::Word,
    ) -> Option<()> {
        None
    }
}
