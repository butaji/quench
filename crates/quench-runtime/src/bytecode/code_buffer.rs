//! A function's code as a front-end states it. The row constructors (`Emit`, one per opcode row)
//! encode fields; `Operations` holds the choices between opcodes of one operation (`make_object`,
//! `jump_if`) and the operand encodings (call windows, field bases), so a front-end names
//! operations and operands, never an opcode or a field slot. `CodeBuffer` packs instructions,
//! spilling to a wide record where a field does not fit the packed one.
use super::{
    Atom, Emit, FieldBase, ImmediateLayout, Instr, Op, Operand, RETURN_REGISTER, Register,
    WideInstruction, env_local_twin, wide_entry_mut,
};

/// The field count `MakeObject2` builds, its values in two consecutive registers.
const OBJECT_PAIR_FIELDS: u16 = 2;

/// An instruction's offset in its function's code, as a jump names its target and a patch its jump.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pc(usize);

impl Pc {
    /// The target a forward jump names until `patch_jump` sets it.
    pub const UNPATCHED: Pc = Pc(0);
}

impl From<usize> for Pc {
    fn from(offset: usize) -> Self {
        Self(offset)
    }
}

impl From<Pc> for usize {
    fn from(pc: Pc) -> Self {
        pc.0
    }
}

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
            Self::Returned(register) => Register::from_raw(register.raw() | RETURN_REGISTER),
        }
    }
}

impl CodeBuffer {
    /// The offset the next instruction takes.
    pub fn pc(&self) -> Pc {
        Pc::from(self.code.len())
    }

    /// The instructions and wide records, as a `FunctionDraft` holds them.
    pub fn into_parts(self) -> (Vec<Instr>, Vec<WideInstruction>) {
        (self.code, self.wide)
    }

    fn spill(&mut self, op: Op, a: u16, b: u16, c: u16, imm: u32) -> Instr {
        self.wide.push(WideInstruction::new(op, a, b, c, imm));
        Instr::wide(self.wide.len() - 1).expect("wide index fits")
    }

    /// Points the jump at `jump` to `target`: its immediate, every jump's target field.
    pub fn patch_jump(&mut self, jump: Pc, target: Pc) {
        let target = usize::from(target) as u32;
        let packed = self.code[usize::from(jump)];
        if packed.is_wide() {
            let record = wide_entry_mut(&mut self.wide, packed);
            *record = WideInstruction::new(record.op(), record.a(), record.b(), record.c(), target);
            return;
        }
        let old = packed.as_wide();
        let (op, a, b, c) = (old.op(), old.a(), old.b(), old.c());
        self.code[usize::from(jump)] =
            Instr::try_new(op, a, b, c, target).unwrap_or_else(|| self.spill(op, a, b, c, target));
    }
}

impl Emit for CodeBuffer {
    fn emit_op(&mut self, op: Op, a: Register, b: Register, c: Register, imm: u32) -> Pc {
        let (a, b, c) = (a.raw(), b.raw(), c.raw());
        let pc = self.pc();
        let instruction =
            Instr::try_new(op, a, b, c, imm).unwrap_or_else(|| self.spill(op, a, b, c, imm));
        self.code.push(instruction);
        pc
    }
}

/// The operations whose opcode or operand encoding is the runtime's choice, over any `Emit`.
pub trait Operations: Emit {
    /// A jump to `target` (a forward one names any target and is patched).
    fn jump(&mut self, target: Pc) -> Pc {
        self.emit_jump(usize::from(target) as u32)
    }

    /// A jump to `target` taken when `condition`'s truth under `truth` (the front-end's truth
    /// rule, a `JumpFalse`/`JumpTrue` flag) is `when`.
    fn jump_if(&mut self, condition: Register, truth: u16, when: bool, target: Pc) -> Pc {
        let op = if when { Op::JumpTrue } else { Op::JumpFalse };
        self.emit_op(
            op,
            condition,
            Register::from_raw(truth),
            Register::from_raw(0),
            usize::from(target) as u32,
        )
    }

    /// A jump to `target` taken unless the comparison `operator` (a binary operator code) holds
    /// of `left` and `right`.
    fn jump_unless(&mut self, operator: u32, left: Operand, right: Operand, target: Pc) -> Pc {
        let operator = u16::try_from(operator).expect("comparison operator code fits a field");
        self.emit_jump_binary_false(operator, left, right, usize::from(target) as u32)
    }

    /// A read of the field `name` of the object in `base`, through the cache site `site`.
    fn get_field(&mut self, result: Register, base: Register, site: u16, name: Atom) -> Pc {
        self.emit_get_field(result, FieldBase::register(base).0, site, name.raw())
    }

    /// An object of the named fields of the object site `site`, their values in `count`
    /// registers from `values`.
    fn make_object(&mut self, result: Register, values: Register, count: u16, site: u32) -> Pc {
        if count == OBJECT_PAIR_FIELDS {
            return self.emit_make_object2(result, values, values.offset(1), site);
        }
        self.emit_make_object_literal(result, values, count, site)
    }

    /// A call of `callee` with `this` over the argument window `arguments`.
    fn call(
        &mut self,
        result: CallResult,
        callee: Register,
        this: Register,
        arguments: Window,
    ) -> Pc {
        let window = ImmediateLayout::call_immediate(arguments.base, arguments.count, false, false);
        self.emit_call(result.field(), callee, this, window)
    }

    /// A call whose arguments are the elements of the array in `arguments`.
    fn call_spread(
        &mut self,
        result: CallResult,
        callee: Register,
        this: Register,
        arguments: Register,
    ) -> Pc {
        let window = ImmediateLayout::call_immediate(arguments, 1, false, false);
        self.emit_call_array(result.field(), callee, this, window)
    }
}

impl<E: Emit + ?Sized> Operations for E {}

/// Every relocatable frame-local access of `code` and `wide` rewritten to its environment twin
/// (`env_local_twin`), for an activation whose environment holds all its local slots.
pub(crate) fn locals_to_environment(code: &mut [Instr], wide: &mut [WideInstruction]) {
    for instruction in code {
        if instruction.op().is_relocatable_local_access() {
            instruction.set_op(env_local_twin(instruction.op()));
        }
    }
    for instruction in wide {
        if instruction.op().is_relocatable_local_access() {
            instruction.set_op(env_local_twin(instruction.op()));
        }
    }
}
