//! The argument window of a call: what the caller's registers hold (`Passed`) and the fill that
//! writes a callee's window from them (`fill_by_rows`).

use super::super::super::region::Region;
use super::super::{Stage, word_offset};
use crate::bytecode::Register;

/// The arguments a call passes, where the caller's registers hold them.
#[derive(Clone, Copy)]
pub enum Passed<'a, W> {
    /// `count` consecutive words at `arguments`.
    Window { arguments: W, count: u16 },
    /// The words of the caller's file at `file` that the register numbers `registers` name, in order.
    List { file: W, registers: &'a [Register] },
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
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn fill_by_rows<S: Stage + ?Sized>(
    stage: &mut S,
    top: S::Word,
    undefined: S::Word,
    prefix: &[u64],
    passed: Passed<'_, S::Word>,
    registers: u16,
) {
    let next = fill_prefix(stage, top, prefix, registers);
    let next = fill_passed(stage, top, passed, registers, next);
    fill_undefined(stage, top, undefined, next, registers);
}

#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn store_register<S: Stage + ?Sized>(stage: &mut S, top: S::Word, register: u16, value: S::Word) {
    stage.store_u64(
        Region::Frame.mutable(),
        top,
        word_offset(Register::from_raw(register)),
        value,
    );
}

/// Stores the prefix words into the first registers, returning the next free register.
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn fill_prefix<S: Stage + ?Sized>(
    stage: &mut S,
    top: S::Word,
    prefix: &[u64],
    registers: u16,
) -> u16 {
    let mut next = 0_u16;
    for bits in prefix.iter().take(usize::from(registers)) {
        let value = stage.constant(*bits);
        store_register(stage, top, next, value);
        next += 1;
    }
    next
}

/// Stores the passed arguments that the window has room for, returning the next free register.
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn fill_passed<S: Stage + ?Sized>(
    stage: &mut S,
    top: S::Word,
    passed: Passed<'_, S::Word>,
    registers: u16,
    mut next: u16,
) -> u16 {
    for index in 0..passed.count().min(usize::from(registers - next)) {
        let value = match passed {
            Passed::Window { arguments, .. } => stage.load_u64(
                Region::Frame.mutable(),
                arguments,
                word_offset(Register::from_raw(index as u16)),
            ),
            Passed::List { file, registers } => {
                stage.load_u64(Region::Frame.mutable(), file, word_offset(registers[index]))
            }
        };
        store_register(stage, top, next, value);
        next += 1;
    }
    next
}

/// Stores `undefined` into every register from `from` to the window's end.
#[cfg_attr(not(stencil_build), inline)]
#[cfg_attr(stencil_build, inline(always))]
fn fill_undefined<S: Stage + ?Sized>(
    stage: &mut S,
    top: S::Word,
    undefined: S::Word,
    from: u16,
    registers: u16,
) {
    for register in from..registers {
        store_register(stage, top, register, undefined);
    }
}
