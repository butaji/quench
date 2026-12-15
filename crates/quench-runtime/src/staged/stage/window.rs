//! The argument window of a call: what the caller's registers hold (`Passed`) and the fill that
//! writes a callee's window from them (`fill_by_rows`).

use super::super::region::Region;
use super::{Stage, word_offset};
use crate::bytecode::Register;

/// The arguments a call passes, where the caller's registers hold them.
#[derive(Clone, Copy)]
pub enum Passed<'a, W> {
    /// `count` consecutive words at `arguments`.
    Window { arguments: W, count: u16 },
    /// The words of the caller's file at `file` that the register numbers `registers` name, in order.
    List { file: W, registers: &'a [u16] },
}

impl<W> Passed<'_, W> {
    /// How many arguments are passed.
    #[inline]
    pub(crate) fn count(&self) -> usize {
        match self {
            Self::Window { count, .. } => usize::from(*count),
            Self::List { registers, .. } => registers.len(),
        }
    }
}

/// `fill_window` as one store per register of the window: the prefix, the arguments the window
/// holds room for, then `undefined`.
#[inline(always)]
pub fn fill_by_rows<S: Stage + ?Sized>(
    stage: &mut S,
    top: S::Word,
    undefined: S::Word,
    prefix: &[u64],
    passed: Passed<'_, S::Word>,
    registers: u16,
) {
    let mut next = 0_u16;
    for bits in prefix.iter().take(usize::from(registers)) {
        let value = stage.constant(*bits);
        stage.store_u64(Region::Frame.mutable(), top, word_offset(Register::from_raw(next)), value);
        next += 1;
    }
    for index in 0..passed.count().min(usize::from(registers - next)) {
        let value = match passed {
            Passed::Window { arguments, .. } => stage.load_u64(
                Region::Frame.mutable(),
                arguments,
                word_offset(Register::from_raw(index as u16)),
            ),
            Passed::List { file, registers } => {
                stage.load_u64(Region::Frame.mutable(), file, word_offset(Register::from_raw(registers[index])))
            }
        };
        stage.store_u64(Region::Frame.mutable(), top, word_offset(Register::from_raw(next)), value);
        next += 1;
    }
    for register in next..registers {
        stage.store_u64(
            Region::Frame.mutable(),
            top,
            word_offset(Register::from_raw(register)),
            undefined,
        );
    }
}
