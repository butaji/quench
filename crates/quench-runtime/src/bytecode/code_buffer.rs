//! A function's code as a front-end states it. The row constructors (`Emit`, one per opcode row)
//! encode fields; `Operations` holds the choices between opcodes of one operation (`make_object`,
//! `jump_if`) and the operand encodings (call windows, field bases), so a front-end names
//! operations and operands, never an opcode or a field slot. `CodeBuffer` packs instructions,
//! spilling to a wide record where a field does not fit the packed one.
use super::{
    Atom, Emit, FieldBase, ImmediateLayout, Instr, Op, Operand, RETURN_REGISTER, Register,
    WideInstruction, env_local_twin,
};
use crate::vm::operations::{BINARY_OP_VALUE_EQUAL, BINARY_OP_VALUE_NOT_EQUAL, binary_operator};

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


    /// A jump on the temporary `condition`, taken where its truth under `truth` is `when`. When the
    /// comparison that wrote `condition` is the instruction before it, the pair fuses into one
    /// comparison jump (`take_comparison`). The caller states that nothing reads `condition` after
    /// this jump and that no label was taken between the two instructions.
    pub fn jump_on_temp(&mut self, condition: Register, truth: u16, when: bool, target: Pc) -> Pc {
        let Some((operator, left, right)) = self.take_comparison(condition) else {
            return self.jump_if(condition, truth, when, target);
        };
        if !when {
            return self.jump_unless(operator, left, right, target);
        }
        // A comparison jumps only on failure, so a taken branch skips over an unconditional jump.
        let skip = self.jump_unless(operator, left, right, Pc::UNPATCHED);
        let taken = self.jump(target);
        let end = self.pc();
        self.patch_jump(skip, end);
        taken
    }

    /// Removes the comparison that is the last instruction and writes `condition`, returning its
    /// operator and operands. A spilled comparison stays as it is.
    fn take_comparison(&mut self, condition: Register) -> Option<(u32, Operand, Operand)> {
        let last = *self.code.last()?;
        if last.is_wide()
            || last.op() != Op::Binary
            || last.result_register() != condition
            || !is_comparison(last.binary_operator())
        {
            return None;
        }
        self.code.pop();
        Some((last.binary_operator(), last.operand_b(), last.operand_c()))
    }

    /// Points the jump at `jump` to `target`: its immediate, every jump's target field.
    pub fn patch_jump(&mut self, jump: Pc, target: Pc) {
        patch_at(&mut self.code, &mut self.wide, usize::from(jump), usize::from(target) as u32)
            .expect("wide index fits");
    }
}

/// `row` as an instruction: packed when its fields fit, else spilled to `wide` as a marker. `Err`
/// when the spilled index is past the marker's domain; nothing is spilled then.
pub(crate) fn pack_row(wide: &mut Vec<WideInstruction>, row: WideInstruction) -> Result<Instr, ()> {
    if let Some(instruction) = Instr::try_new(row.op(), row.a(), row.b(), row.c(), row.imm()) {
        return Ok(instruction);
    }
    let marker = Instr::wide(wide.len()).ok_or(())?;
    wide.push(row);
    Ok(marker)
}

/// Points the instruction at `at` to the jump `target`: its immediate when it packs, else its wide
/// record. `Err` when the spilled record is past the marker's domain; the code is unchanged then.
pub(crate) fn patch_at(
    code: &mut [Instr],
    wide: &mut Vec<WideInstruction>,
    at: usize,
    target: u32,
) -> Result<(), ()> {
    let mut packed = code[at];
    if packed.is_wide() {
        wide.get_mut(packed.wide_index()).ok_or(())?.set_jump_target(target);
        return Ok(());
    }
    if packed.try_set_jump_target(target) {
        code[at] = packed;
        return Ok(());
    }
    let mut row = packed.as_wide();
    row.set_jump_target(target);
    code[at] = pack_row(wide, row)?;
    Ok(())
}

/// Whether a binary operator code is a comparison, whose Boolean a fused jump tests without it: the
/// relations and equalities of `binary_operator`, and the Lua equalities.
fn is_comparison(operator: u32) -> bool {
    operator <= binary_operator::GreaterEqualThan
        || matches!(operator, BINARY_OP_VALUE_EQUAL | BINARY_OP_VALUE_NOT_EQUAL)
}

impl Emit for CodeBuffer {
    fn emit_op(&mut self, op: Op, a: Register, b: Register, c: Register, imm: u32) -> Pc {
        let row = WideInstruction::new(op, a.raw(), b.raw(), c.raw(), imm);
        let pc = self.pc();
        self.code.push(pack_row(&mut self.wide, row).expect("wide index fits"));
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
