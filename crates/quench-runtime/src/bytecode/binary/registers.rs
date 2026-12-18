//! Register operands keep their family up to the instruction or table encoding.
use super::{BinaryReader, BinaryWriter, Register};

impl BinaryWriter {
    pub(super) fn register(&mut self, register: Register) {
        self.u16(register.raw());
    }

    pub(super) fn registers(&mut self, registers: &[Register]) {
        self.list(registers, |out, register| out.register(*register));
    }
}

impl BinaryReader<'_> {
    pub(super) fn register(&mut self) -> Result<Register, String> {
        self.u16().map(Register::from_raw)
    }

    pub(super) fn registers(&mut self) -> Result<Vec<Register>, String> {
        self.list(Self::register)
    }
}

#[cfg(test)]
#[path = "registers/tests.rs"]
mod tests;
