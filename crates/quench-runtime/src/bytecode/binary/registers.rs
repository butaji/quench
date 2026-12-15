//! Register operands keep their family up to the instruction or table encoding.
use super::{BinaryReader, BinaryWriter, Register};

impl BinaryWriter {
    pub(super) fn register(&mut self, register: Register) {
        self.u16(register.raw());
    }

    pub(super) fn registers(&mut self, registers: &[Register]) {
        self.u32(registers.len() as u32);
        for &register in registers {
            self.register(register);
        }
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
mod tests {
    use super::*;
    use crate::bytecode::Atom;
    use super::super::AtomEncoding;

    #[test]
    fn compact_renaming_preserves_register_order_and_bytes() {
        let args = [0, 127, 128, 7, u16::MAX, 7].map(Register::from_raw);
        for packed in [false, true] {
            let mut out = BinaryWriter::with_atoms(AtomEncoding::Compact(Default::default()));
            out.packed = packed;
            out.atom(Atom::from_raw(7));
            let start = out.bytes.len();
            out.registers(&args);
            let mut legacy = BinaryWriter::new();
            legacy.packed = packed;
            legacy.u16s(&args.map(Register::raw));
            assert_eq!(&out.bytes[start..], legacy.bytes.as_slice());
            out.atom(Atom::from_raw(7));

            let mut input = BinaryReader::new(&out.bytes);
            input.packed = packed;
            input.atoms = Some([481].into());
            assert_eq!(input.atom().unwrap(), Atom::from_raw(481));
            assert_eq!(input.registers().unwrap(), args);
            assert_eq!(input.atom().unwrap(), Atom::from_raw(481));
            input.finish().unwrap();
        }
    }

    #[test]
    fn a_truncated_argument_list_fails_at_the_edge() {
        for packed in [false, true] {
            let mut out = BinaryWriter::new();
            out.packed = packed;
            out.registers(&[Register::from_raw(u16::MAX)]);
            out.bytes.pop();
            let mut input = BinaryReader::new(&out.bytes);
            input.packed = packed;
            assert!(input.registers().is_err());
        }
    }
}
