use super::exact::ExactNumber;
use super::io::HostCallKind;
use crate::Value;
use crate::bytecode::{Operand, OperandRef, Register, ResidualProgram, WideInstruction};

#[derive(Clone, Copy)]
pub(super) enum LuaCall {
    ParseNumber(&'static crate::staged::host_rows::NumberParser),
    Print,
}

#[derive(Clone, Copy)]
pub(super) enum Slot {
    Value(Value),
    ArgumentText(u32),
    LuaArgument(i64),
    Number(ExactNumber),
    Nil,
    Process,
    Console,
    Arguments,
    Globals,
    HostCall(HostCallKind),
    LuaCall(LuaCall),
}

pub(super) struct Frame {
    pub(super) registers: Vec<Slot>,
    pub(super) words: Vec<u64>,
    pub(super) lua_numbers: Vec<Option<ExactNumber>>,
    pub(super) loop_states: Vec<Option<super::exact::ExactLoopState>>,
    pub(super) locals: Vec<Slot>,
}

impl Frame {
    pub(super) fn new(registers: usize, locals: usize) -> Self {
        Self {
            registers: vec![Slot::Value(Value::UNDEFINED); registers],
            words: vec![Value::UNDEFINED.to_bits(); registers],
            lua_numbers: vec![None; registers],
            loop_states: vec![None; registers],
            locals: vec![Slot::Value(Value::UNDEFINED); locals],
        }
    }

    pub(super) fn write(&mut self, register: Register, value: Slot) {
        let index = register.index();
        self.registers[index] = value;
        self.words[index] = value.word();
        self.lua_numbers[index] = match value {
            Slot::Number(number) => Some(number),
            _ => None,
        };
    }

    pub(super) fn sync(&mut self, instruction: WideInstruction) {
        for register in instruction.written_registers() {
            let value = Value::from_bits(self.words[register.index()]);
            self.write(register, Slot::Value(value));
        }
    }

    pub(super) fn sync_lua(&mut self, instruction: WideInstruction) {
        for register in instruction.written_registers() {
            let value = self.lua_numbers[register.index()].map_or(Slot::Nil, Slot::Number);
            self.write(register, value);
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

    pub(super) fn read_lua_operand(
        &self,
        operand: Operand,
        constants: &[Option<ExactNumber>],
    ) -> Option<Slot> {
        match operand.decode()? {
            OperandRef::Register(register) => self.registers.get(register.index()).copied(),
            OperandRef::Local(slot) => self.locals.get(usize::from(slot)).copied(),
            OperandRef::Constant(index) => Some(
                constants
                    .get(usize::from(index))
                    .copied()
                    .flatten()
                    .map_or(Slot::Nil, Slot::Number),
            ),
            OperandRef::Field(_) => None,
        }
    }
}

impl Slot {
    fn word(self) -> u64 {
        match self {
            Self::Value(value) => value.to_bits(),
            Self::Number(ExactNumber::Int(value)) => Value::number(value as f64).to_bits(),
            Self::Number(ExactNumber::Float(value)) => {
                Value::from_float_bits64(value.to_bits()).to_bits()
            }
            _ => Value::UNDEFINED.to_bits(),
        }
    }
}
