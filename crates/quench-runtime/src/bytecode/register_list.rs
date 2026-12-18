//! The registers a literal's elements were evaluated into: data a staged allocation row
//! carries, so the elements need not be contiguous.

use crate::bytecode::Register;

/// The most elements a literal evaluates into registers before its array is made, and so the
/// longest list a staged row holds (`RegisterList`).
pub const ARRAY_LITERAL_WINDOW: usize = 8;

/// Up to `ARRAY_LITERAL_WINDOW` registers, in element order, held inline.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RegisterList {
    registers: [Register; ARRAY_LITERAL_WINDOW],
    pub count: u8,
}

impl RegisterList {
    /// The list of `count` registers `register` names by index; `None` past the window.
    pub(crate) fn collect(
        count: usize,
        mut register: impl FnMut(usize) -> Register,
    ) -> Option<Self> {
        let count = u8::try_from(count)
            .ok()
            .filter(|count| usize::from(*count) <= ARRAY_LITERAL_WINDOW)?;
        let mut registers = [Register::from_raw(0); ARRAY_LITERAL_WINDOW];
        for (index, slot) in registers.iter_mut().take(usize::from(count)).enumerate() {
            *slot = register(index);
        }
        Some(Self { registers, count })
    }

    /// The registers, in element order.
    pub fn registers(&self) -> &[Register] {
        &self.registers[..usize::from(self.count)]
    }
}

#[cfg(test)]
#[path = "register_list/tests.rs"]
mod tests;
