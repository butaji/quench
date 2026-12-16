//! A counted loop's window as a row's frame view (`numeric::counted_row`): the window's five registers are the frame
//! slots from the one at hole `HOLE_A`, named by the window `WINDOW` that starts past the places' own registers, and
//! the frame keeps them tagged, as the interpreter's frame does (`View::TAGGED_NUMBERS`). The visible register is the
//! row's destination place.

use crate::bytecode::{LoopWindow, Register};
use crate::places::View;
use crate::words::HOLE_B;

/// The window the row's step names: the registers past `RIGHT`, which no place names.
pub(super) const WINDOW: LoopWindow = LoopWindow::from_base(Register::from_raw(HOLE_B as u16 + 1));

/// The window's frame slots, from the address of its first.
#[derive(Clone, Copy)]
pub(super) struct Window {
    pub(super) first: usize,
}

impl Window {
    /// The address of the slot that holds `register`, where it is one of the window's.
    #[inline(always)]
    fn slot(&self, register: Register) -> Option<usize> {
        let index = register.raw().checked_sub(WINDOW.counter().raw()).filter(|index| usize::from(*index) < WINDOW.registers().len())?;
        Some(self.first + usize::from(index) * core::mem::size_of::<u64>())
    }
}

impl View for Window {
    type Plans = crate::staged::NoPlans;
    const TAGGED_NUMBERS: bool = true;

    #[inline(always)]
    fn plans(&self) -> crate::staged::NoPlans {
        crate::staged::NoPlans
    }

    #[inline(always)]
    fn read_override(&self, register: Register) -> Option<u64> {
        self.tagged_override(register)
    }

    #[inline(always)]
    fn tagged_override(&self, register: Register) -> Option<u64> {
        // SAFETY: the window's slots are live registers of the activation.
        self.slot(register).map(|slot| unsafe { (slot as *const u64).read() })
    }

    #[inline(always)]
    fn write_override(&self, register: Register, value: u64) -> bool {
        let Some(slot) = self.slot(register) else {
            return false;
        };
        // SAFETY: as `tagged_override`.
        unsafe { (slot as *mut u64).write(value) };
        true
    }
}

impl crate::places::StepView for Window {}
