use super::io::HostCallKind;
use crate::Value;
use crate::bytecode::{Operand, OperandRef, Register, ResidualProgram, WideInstruction};

#[derive(Clone, Copy)]
pub(super) enum Slot {
    Value(Value),
    ArgumentText(u32),
    Process,
    Console,
    Arguments,
    HostCall(HostCallKind),
}

pub(super) struct Frame {
    pub(super) registers: Vec<Slot>,
    pub(super) words: Vec<u64>,
    pub(super) locals: Vec<Slot>,
}

impl Frame {
    pub(super) fn new(registers: usize, locals: usize) -> Self {
        Self {
            registers: vec![Slot::Value(Value::UNDEFINED); registers],
            words: vec![Value::UNDEFINED.to_bits(); registers],
            locals: vec![Slot::Value(Value::UNDEFINED); locals],
        }
    }

    pub(super) fn write(&mut self, register: Register, value: Slot) {
        self.registers[register.index()] = value;
        self.words[register.index()] = value.word();
    }

    pub(super) fn sync(&mut self, instruction: WideInstruction) {
        for register in instruction.written_registers() {
            self.registers[register.index()] =
                Slot::Value(Value::from_bits(self.words[register.index()]));
        }
    }

    pub(super) fn read_operand(&self, operand: Operand, program: &ResidualProgram) -> Option<Slot> {
        match operand.decode()? {
            OperandRef::Register(register) => self.registers.get(register.index()).copied(),
            OperandRef::Local(slot) => self.locals.get(usize::from(slot)).copied(),
            OperandRef::Constant(index) => {
                super::super::transfer::typed_constant(program, usize::from(index))
                    .map(|c| Slot::Value(c.value))
            }
            OperandRef::Field(_) => None,
        }
    }
}

impl Slot {
    fn word(self) -> u64 {
        match self {
            Self::Value(value) => value.to_bits(),
            _ => Value::UNDEFINED.to_bits(),
        }
    }
}
