//! A function's code as a front-end states it: one method per operation, each encoding its
//! opcode's fields (`opcodes!` rows) and spilling to a wide record where a field does not fit
//! the packed one. A front-end names operations and operands, never an opcode or a field slot;
//! the choices between opcodes of one operation (`make_object`, `jump_if`) are the runtime's.
use super::{
    Atom, FieldBase, ImmediateLayout, Instr, Op, Operand, RETURN_REGISTER, Register,
    WideInstruction,
};

/// The field count `MakeObject2` builds, its values in two consecutive registers.
const OBJECT_PAIR_FIELDS: u16 = 2;

/// An instruction's offset in its function's code, as a jump names its target and a patch its jump.
pub type Pc = usize;

/// A function's instructions and the wide records its spilled ones name.
#[derive(Default)]
pub struct CodeBuffer {
    code: Vec<Instr>,
    wide: Vec<WideInstruction>,
}

/// A call's argument window: `count` registers from `base`.
#[derive(Clone, Copy)]
pub struct Window {
    pub base: Register,
    pub count: u16,
}

/// Where a call's result goes: a register, or the caller's own return (a tail call).
#[derive(Clone, Copy)]
pub enum CallResult {
    To(Register),
    Returned(Register),
}

impl CallResult {
    const fn field(self) -> Register {
        match self {
            Self::To(register) => register,
            Self::Returned(register) => register | RETURN_REGISTER,
        }
    }
}

impl CodeBuffer {
    /// The offset the next instruction takes.
    pub fn pc(&self) -> Pc {
        self.code.len()
    }

    /// The instructions and wide records, as a `FunctionDraft` holds them.
    pub fn into_parts(self) -> (Vec<Instr>, Vec<WideInstruction>) {
        (self.code, self.wide)
    }

    fn emit(&mut self, op: Op, a: Register, b: Register, c: Register, imm: u32) -> Pc {
        let pc = self.pc();
        let instruction =
            Instr::try_new(op, a, b, c, imm).unwrap_or_else(|| self.spill(op, a, b, c, imm));
        self.code.push(instruction);
        pc
    }

    fn spill(&mut self, op: Op, a: Register, b: Register, c: Register, imm: u32) -> Instr {
        self.wide.push(WideInstruction::new(op, a, b, c, imm));
        Instr::wide(self.wide.len() - 1).expect("wide index fits")
    }

    /// Points the jump at `jump` to `target`: its immediate, every jump's target field.
    pub fn patch_jump(&mut self, jump: Pc, target: Pc) {
        let target = target as u32;
        let packed = self.code[jump];
        if packed.is_wide() {
            let record = &mut self.wide[packed.wide_index()];
            *record = WideInstruction::new(record.op(), record.a(), record.b(), record.c(), target);
            return;
        }
        let old = packed.as_wide();
        let (op, a, b, c) = (old.op(), old.a(), old.b(), old.c());
        self.code[jump] =
            Instr::try_new(op, a, b, c, target).unwrap_or_else(|| self.spill(op, a, b, c, target));
    }

    /// A jump to `target` (a forward one names any target and is patched, `patch_jump`).
    pub fn jump(&mut self, target: Pc) -> Pc {
        self.emit(Op::Jump, 0, 0, 0, target as u32)
    }

    /// A jump to `target` taken when `condition`'s truth under `truth` (the front-end's truth
    /// rule, a `JumpFalse`/`JumpTrue` flag) is `when`.
    pub fn jump_if(&mut self, condition: Register, truth: u16, when: bool, target: Pc) -> Pc {
        let op = if when { Op::JumpTrue } else { Op::JumpFalse };
        self.emit(op, condition, truth, 0, target as u32)
    }

    /// A jump to `target` taken unless the comparison `operator` (a binary operator code) holds
    /// of `left` and `right`.
    pub fn jump_unless(&mut self, operator: u32, left: Operand, right: Operand, target: Pc) -> Pc {
        let operator = u16::try_from(operator).expect("comparison operator code fits a field");
        self.emit(
            Op::JumpBinaryFalse,
            operator,
            left.0,
            right.0,
            target as u32,
        )
    }

    pub fn load_const(&mut self, result: Register, constant: u32) -> Pc {
        self.emit(Op::LoadConst, result, 0, 0, constant)
    }

    pub fn move_value(&mut self, result: Register, source: Register) -> Pc {
        self.emit(Op::Move, result, source, 0, 0)
    }

    pub fn load_local(&mut self, result: Register, slot: u32) -> Pc {
        self.emit(Op::LoadLocal, result, 0, 0, slot)
    }

    pub fn store_local(&mut self, value: Register, slot: u32) -> Pc {
        self.emit(Op::StoreLocal, value, 0, 0, slot)
    }

    /// A read of the captured binding `place` (its depth and slot, `CaptureDepthAndSlot`).
    pub fn load_capture(&mut self, result: Register, place: u32) -> Pc {
        self.emit(Op::LoadCapture, result, 0, 0, place)
    }

    pub fn store_capture(&mut self, value: Register, place: u32) -> Pc {
        self.emit(Op::StoreCapture, value, 0, 0, place)
    }

    /// A global read of `name` through the cache site `site`.
    pub fn load_name(&mut self, result: Register, site: u16, name: Atom) -> Pc {
        self.emit(Op::LoadName, result, 0, site, name)
    }

    pub fn make_closure(&mut self, result: Register, function: u32) -> Pc {
        self.emit(Op::MakeClosure, result, 0, 0, function)
    }

    pub fn binary(&mut self, result: Register, operator: u32, left: Operand, right: Operand) -> Pc {
        self.emit(Op::Binary, result, left.0, right.0, operator)
    }

    pub fn unary(&mut self, result: Register, operator: u32, source: Register) -> Pc {
        self.emit(Op::Unary, result, source, 0, operator)
    }

    pub fn get_field(&mut self, result: Register, base: Register, site: u16, name: Atom) -> Pc {
        self.emit(
            Op::GetField,
            result,
            FieldBase::register(base).0,
            site,
            name,
        )
    }

    pub fn set_field(&mut self, value: Register, base: Register, site: u16, name: Atom) -> Pc {
        self.emit(Op::SetField, value, base, site, name)
    }

    pub fn get_index(&mut self, result: Register, base: Register, key: Register) -> Pc {
        self.emit(Op::GetIndex, result, base, key, 0)
    }

    pub fn set_index(&mut self, value: Register, base: Register, key: Register) -> Pc {
        self.emit(Op::SetIndex, value, base, key, 0)
    }

    /// An array of `length` elements, each defined after it (`define_array_element`); `flags` its
    /// element facts (`MakeArray`'s `c`, a 1-based origin).
    pub fn make_array(&mut self, result: Register, flags: u16, length: u32) -> Pc {
        self.emit(Op::MakeArray, result, 0, flags, length)
    }

    pub fn define_array_element(&mut self, value: Register, array: Register, index: u32) -> Pc {
        self.emit(Op::DefineArrayElement, value, array, 0, index)
    }

    /// An object of the named fields of the object site `site`, their values in `count`
    /// registers from `values`.
    pub fn make_object(&mut self, result: Register, values: Register, count: u16, site: u32) -> Pc {
        if count == OBJECT_PAIR_FIELDS {
            return self.emit(Op::MakeObject2, result, values, values + 1, site);
        }
        self.emit(Op::MakeObjectLiteral, result, values, count, site)
    }

    /// A fresh copy of the environment clone `plan` (`EnvironmentClones`), as a loop iteration's.
    pub fn clone_env(&mut self, plan: u32) -> Pc {
        self.emit(Op::CloneEnv, 0, 0, 0, plan)
    }

    pub fn call(
        &mut self,
        result: CallResult,
        callee: Register,
        this: Register,
        arguments: Window,
    ) -> Pc {
        let window = ImmediateLayout::call_immediate(arguments.base, arguments.count, false, false);
        self.emit(Op::Call, result.field(), callee, this, window)
    }

    /// A call whose arguments are the elements of the array in `arguments`.
    pub fn call_spread(
        &mut self,
        result: CallResult,
        callee: Register,
        this: Register,
        arguments: Register,
    ) -> Pc {
        let window = ImmediateLayout::call_immediate(arguments, 1, false, false);
        self.emit(Op::CallArray, result.field(), callee, this, window)
    }

    pub fn ret(&mut self, value: Register) -> Pc {
        self.emit(Op::Return, value, 0, 0, 0)
    }

    pub fn throw(&mut self, value: Register) -> Pc {
        self.emit(Op::Throw, value, 0, 0, 0)
    }
}
