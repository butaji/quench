//! Splicing a callee's instruction into its caller: the rule that gives each callee instruction
//! its caller instructions (`into`), the length of that splice (`length`), and the reads a
//! callee instruction names, which the unfolding and the callers' scans take.

use super::*;

/// How a call completes in its caller: the move of the value to the call's result and the jump past the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completion {
    /// Both always (a layout that fixes each completion's length).
    Always,
    /// The move unless the value is the result already, the jump unless the instruction is the callee's `last` reached.
    Elide { last: bool },
}

/// Where a callee instruction goes in its caller: its registers (`register`), `this`, the call's `result`, the
/// `continuation` past the call, its jump targets (`target`) and how it completes.
pub struct Frame<'a> {
    pub register: &'a dyn Fn(Register) -> Register,
    pub this: Register,
    pub result: Register,
    pub continuation: u32,
    pub target: &'a dyn Fn(u32) -> Option<u32>,
    pub completion: Completion,
    pub allow_empty_return: bool,
}

/// The caller instructions a callee `instruction` is in `frame`, the one rule every splicing tier applies: a
/// `Return` completes the call, an instruction that returns its result computes it and completes, `LoadThis` is
/// a move of `this`, a store through `this` one through its register, and anything else is renamed; `None`
/// where the instruction names a field no rename covers.
/// The callee instruction `plain` over the caller's registers, with `this` taken from the call's receiver.
fn this_or_renamed(plain: WideInstruction, frame: &Frame<'_>) -> Option<WideInstruction> {
    if let Some(kept) = kept_nested_read(plain, frame) {
        return Some(kept);
    }
    match plain.op() {
        Op::LoadThis => Some(crate::staged::meaning::move_instruction(
            (frame.register)(plain.result_register()),
            frame.this,
        )),
        op => match this_store(op) {
            Some(store) => Some(WideInstruction::new(
                store,
                (frame.register)(plain.register_a()).raw(),
                frame.this.raw(),
                plain.c(),
                plain.imm(),
            )),
            None => renamed(plain, frame.register, frame.this, frame.target),
        },
    }
}

pub fn into(
    instruction: WideInstruction,
    frame: &Frame<'_>,
) -> Option<smallvec::SmallVec<[WideInstruction; 3]>> {
    let mut out = smallvec::SmallVec::new();
    if instruction.op().is_return() {
        (instruction.result_flags() == 0
            && (frame.allow_empty_return || !instruction.returns_no_values()))
        .then_some(())?;
        complete(frame, (frame.register)(instruction.register_a()), &mut out);
        return Some(out);
    }
    let (plain, returning) = instruction.split_return();
    out.push(this_or_renamed(plain, frame)?);
    if returning {
        complete(
            frame,
            (frame.register)(instruction.result_register()),
            &mut out,
        );
    }
    Some(out)
}

/// How many caller instructions `into` makes of `instruction` where `value_is_result` says whether the value it
/// returns is in the call's result register already.
/// The instructions an always-completing continuation takes.
const ALWAYS_COMPLETION_LENGTH: u32 = 2;

pub fn length(instruction: WideInstruction, completion: Completion, value_is_result: bool) -> u32 {
    let completing = match completion {
        Completion::Always => ALWAYS_COMPLETION_LENGTH,
        Completion::Elide { last } => u32::from(!value_is_result) + u32::from(!last),
    };
    match (instruction.op().is_return(), returns_result(instruction)) {
        (true, _) => completing,
        (false, true) => 1 + completing,
        (false, false) => 1,
    }
}

fn complete(
    frame: &Frame<'_>,
    value: Register,
    out: &mut smallvec::SmallVec<[WideInstruction; 3]>,
) {
    let (moves, jumps) = match frame.completion {
        Completion::Always => (true, true),
        Completion::Elide { last } => (value != frame.result, !last),
    };
    if moves {
        out.push(crate::staged::meaning::move_instruction(
            frame.result,
            value,
        ));
    }
    if jumps {
        out.push(WideInstruction::new(Op::Jump, 0, 0, 0, frame.continuation));
    }
}

/// A nested field lookup (`FieldLookup::Site`) with only its result register renamed: its base is the program's field
/// site's, not an operand, so the splicing tier renames that base itself (`Frame::register`, or `Frame::this` for a
/// `this` base); none for any other instruction, or a result with flags.
fn kept_nested_read(plain: WideInstruction, frame: &Frame<'_>) -> Option<WideInstruction> {
    let nested = plain.op().immediate_role() == ImmediateRole::FieldLookup
        && plain.b() == FieldBase::NESTED
        && plain.result_flags() == 0;
    nested.then(|| {
        let result = (frame.register)(plain.result_register());
        WideInstruction::new(plain.op(), result.raw(), plain.b(), plain.c(), plain.imm())
    })
}

/// The store through a register that a store through `this` is (`SetThisField` → `SetField`).
fn this_store(op: Op) -> Option<Op> {
    match op {
        Op::SetThisField => Some(Op::SetField),
        Op::SetThisFieldStrict => Some(Op::SetFieldStrict),
        _ => None,
    }
}

/// The registers `instruction` reads (`read_registers`), as far as the renamer names them.
pub(super) fn reads(instruction: WideInstruction) -> Vec<Register> {
    read_registers(instruction).unwrap_or_else(|named| named)
}

/// The registers `instruction` reads: every register it names, input windows only, but its result (field A, named first);
/// `Err` with those named so far where the renamer refuses it.
pub fn read_registers(instruction: WideInstruction) -> Result<Vec<Register>, Vec<Register>> {
    let mut registers = Vec::new();
    if visit_reads(instruction, &mut |register| registers.push(register)) {
        Ok(registers)
    } else {
        Err(registers)
    }
}

/// Visit named reads without retaining a vector. A false result means the
/// renamer stopped early and the visitor saw only a prefix.
pub(crate) fn visit_reads(instruction: WideInstruction, visit: &mut dyn FnMut(Register)) -> bool {
    let (instruction, _) = instruction.split_return();
    if let Some(inputs) = crate::staged::counted_loop::inputs(instruction) {
        inputs.for_each(visit);
        return true;
    }
    let mut result = instruction.defined_register().is_some();
    let read = std::cell::RefCell::new(|register| {
        if !std::mem::take(&mut result) {
            visit(register);
        }
    });
    let record = |register: Register| {
        read.borrow_mut()(register);
        register
    };
    renamed(instruction, &record, Register::from_raw(0), &|target| {
        Some(target)
    })
    .is_some()
}
