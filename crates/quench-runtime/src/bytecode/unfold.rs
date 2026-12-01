//! Unfolding a call of a known function (Futamura/Ershov rule 1: a call whose callee is a Static
//! fact folds): the callee's instructions renamed into a window of registers above the caller's,
//! with no activation. Every tier that splices a callee takes it from here, then lowers the
//! instructions as its own (the residual compiler into its body, the stitcher into its rows):
//!
//! * a callee register `r` is `base + r`, except a parameter the callee never writes, which is
//!   read from its argument register itself; a written one is first copied (`Move`);
//! * `this` is the call's receiver register: `LoadThis` a move of it, a field read or store
//!   through `this` one through that register;
//! * a `Return` is a move of its value to the call's result and a jump to the continuation (none
//!   after the last reached instruction); an instruction that returns its result does the same
//!   after it computes;
//! * jump targets are local: `0 ..= code.len()`, where `code.len()` is the continuation.
//!
//! What the callee reads before it writes is undefined in an activation and stale in a window, so
//! such a callee does not unfold; nor does one an instruction of which names a field no rename
//! covers (a local slot, an environment), or one that passes more arguments than the call has.
use super::{
    FieldBase, FieldLayout, Function, ImmediateLayout, ImmediateRole, InstructionField, Op,
    Operand, OperandKind, Register, WideInstruction,
};
use crate::bitset::BitSet;

/// A call site as the unfolding needs it.
#[derive(Clone, Copy, Debug)]
pub struct Site {
    /// The register the call's value goes to.
    pub result: Register,
    /// The receiver register (`this` of the callee).
    pub this: Register,
    /// The first argument register and how many the call passes.
    pub window: Register,
    pub argc: u16,
    /// The first register of the callee's window, above every register the caller holds live.
    pub base: Register,
}

/// A callee unfolded at a site.
#[derive(Debug)]
pub struct Unfolded {
    /// The instructions over the caller's registers, jump targets local (`code.len()` continues).
    pub code: Vec<WideInstruction>,
    /// Each instruction's callee pc; `None` for a parameter copy, which runs before the callee.
    pub origin: Vec<Option<u32>>,
    /// The (window home, argument register) of each parameter read in place.
    pub aliases: Vec<(Register, Register)>,
    /// The callee's registers: the window is `base .. base + registers`.
    pub registers: u16,
}

/// Why a callee does not unfold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// A parameter takes an argument the call does not pass.
    Arguments,
    /// A register is read before the callee writes it.
    Uninitialized,
    /// The window does not fit a register field.
    Registers,
    /// The instruction at this callee pc names a field no rename covers.
    Row(u32),
}

/// The register each parameter is passed to, as (argument index, home register).
pub fn parameter_homes(function: &Function) -> Vec<(u16, Register)> {
    let home = |argument: u16| {
        function
            .parameter_registers
            .map(|base| base + argument)
            .or_else(|| function.promoted_register(argument))
    };
    (0..function.params)
        .filter_map(|argument| home(argument).map(|home| (argument, home)))
        .collect()
}

/// Whether `instruction` returns its result from the frame as it computes it.
pub fn returns_result(instruction: WideInstruction) -> bool {
    instruction.result_flags() == super::RETURN_REGISTER
        && !crate::staged::returns(instruction.op())
        && instruction.op().field_layout(InstructionField::A) == FieldLayout::ResultRegister
        && instruction.defined_register().is_some()
}

/// A callee as the unfolding reads it: its instructions, registers and parameter homes (`parameter_homes`).
#[derive(Clone, Copy)]
pub struct Body<'a> {
    pub code: &'a [WideInstruction],
    pub registers: u16,
    pub homes: &'a [(u16, Register)],
}

/// `callee` unfolded at `site`.
pub fn unfold(callee: Body<'_>, site: Site) -> Result<Unfolded, Refused> {
    let (code, homes) = (callee.code, callee.homes);
    let reached = super::reachable_from(code, [0]);
    if homes.iter().any(|(argument, _)| *argument >= site.argc) {
        return Err(Refused::Arguments);
    }
    u16::try_from(u32::from(site.base) + u32::from(callee.registers))
        .ok()
        .filter(|top| *top <= super::REGISTER_MASK)
        .ok_or(Refused::Registers)?;
    let written = live_written_registers(code, &reached);
    let (copied, aliases) = split_parameters(site, homes, &written);
    let unfolding = Unfolding {
        site,
        base: site.base,
        aliases,
        reached,
        len: code.len(),
    };
    unfolding.initialized(code, homes, callee.registers)?;
    let starts = unfolding.starts(code, copied.len() as u32);
    let mut out = Out::default();
    for (argument, home) in &copied {
        out.push(
            None,
            WideInstruction::new(Op::Move, site.base + home, site.window + argument, 0, 0),
        );
    }
    for (pc, instruction) in live_code(code, &unfolding.reached) {
        unfolding.instruction(pc as u32, instruction, &starts, &mut out)?;
    }
    Ok(Unfolded {
        code: out.code,
        origin: out.origin,
        aliases: unfolding.aliases,
        registers: callee.registers,
    })
}

/// Splits the parameter homes into those the callee writes, which are copied into the window
/// first, and those it never writes, which are read in place from their argument register.
fn split_parameters<'h>(
    site: Site,
    homes: &'h [(u16, Register)],
    written: &[Register],
) -> (Vec<&'h (u16, Register)>, Vec<(Register, Register)>) {
    let (copied, aliased): (Vec<&'h (u16, Register)>, Vec<&'h (u16, Register)>) =
        homes.iter().partition(|(_, home)| written.contains(home));
    let aliases: Vec<(Register, Register)> = aliased
        .iter()
        .map(|(argument, home)| (*home, site.window + argument))
        .collect();
    (copied, aliases)
}

/// The registers still unwritten at a pc once `incoming` joins what is known there, or `None` when
/// nothing new is known.
fn join_unwritten(known: Option<&[bool]>, incoming: Vec<bool>) -> Option<Vec<bool>> {
    match known {
        Some(known) if incoming.iter().zip(known).all(|(new, old)| !new || *old) => None,
        Some(known) => Some(
            known
                .iter()
                .zip(&incoming)
                .map(|(old, new)| *old || *new)
                .collect(),
        ),
        None => Some(incoming),
    }
}

/// The registers unwritten after `instruction` runs from the unwritten set `merged`.
fn unwritten_after(merged: &[bool], instruction: WideInstruction) -> Vec<bool> {
    let mut out = merged.to_vec();
    for register in instruction.written_registers() {
        if let Some(slot) = out.get_mut(usize::from(register)) {
            *slot = false;
        }
    }
    out
}

/// The registers the reached instructions of `code` write.
fn live_written_registers(code: &[WideInstruction], reached: &BitSet) -> Vec<Register> {
    live_code(code, reached)
        .flat_map(|(_, instruction)| instruction.written_registers())
        .collect()
}

/// The reached instructions of `code`, with their pcs.
fn live_code<'a>(
    code: &'a [WideInstruction],
    reached: &'a BitSet,
) -> impl Iterator<Item = (usize, WideInstruction)> + 'a {
    code.iter()
        .copied()
        .enumerate()
        .filter(|(pc, _)| reached.contains(*pc))
}

#[derive(Default)]
struct Out {
    code: Vec<WideInstruction>,
    origin: Vec<Option<u32>>,
}

impl Out {
    fn push(&mut self, origin: Option<u32>, instruction: WideInstruction) {
        self.code.push(instruction);
        self.origin.push(origin);
    }
}

struct Unfolding {
    site: Site,
    base: Register,
    aliases: Vec<(Register, Register)>,
    reached: BitSet,
    len: usize,
}

impl Unfolding {
    fn register(&self, register: Register) -> Register {
        self.aliases
            .iter()
            .find(|(home, _)| *home == register)
            .map_or(self.base + register, |(_, argument)| *argument)
    }

    /// Whether control reaches a callee instruction after `pc`.
    fn reached_after(&self, pc: usize) -> bool {
        (pc + 1..self.len).any(|later| self.reached.contains(later))
    }

    /// The local index each callee pc starts at, after `leading` copies, and the end.
    fn starts(&self, code: &[WideInstruction], leading: u32) -> Vec<u32> {
        let mut at = leading;
        let mut starts = Vec::with_capacity(code.len() + 1);
        for (pc, instruction) in code.iter().enumerate() {
            starts.push(at);
            if self.reached.contains(pc) {
                let value = if instruction.op() == Op::Return {
                    instruction.register_a()
                } else {
                    instruction.a() & super::REGISTER_MASK
                };
                at += length(
                    *instruction,
                    Completion::Elide {
                        last: !self.reached_after(pc),
                    },
                    self.register(value) == self.site.result,
                );
            }
        }
        starts.push(at);
        starts
    }

    /// Refuses a callee that reads a register some path from its entry has not written (the call writes the parameter homes).
    fn initialized(
        &self,
        code: &[WideInstruction],
        homes: &[(u16, Register)],
        registers: u16,
    ) -> Result<(), Refused> {
        let size = usize::from(registers);
        let entry: Vec<bool> = (0..size)
            .map(|register| !homes.iter().any(|(_, home)| usize::from(*home) == register))
            .collect();
        let mut unwritten: Vec<Option<Vec<bool>>> = vec![None; code.len()];
        let mut work = vec![(0usize, entry)];
        while let Some((pc, incoming)) = work.pop() {
            let Some(instruction) = code.get(pc).copied() else {
                continue;
            };
            let Some(merged) = join_unwritten(unwritten[pc].as_deref(), incoming) else {
                continue;
            };
            if reads(instruction)
                .into_iter()
                .any(|register| merged.get(usize::from(register)).copied().unwrap_or(true))
            {
                return Err(Refused::Uninitialized);
            }
            let out = unwritten_after(&merged, instruction);
            unwritten[pc] = Some(merged);
            super::for_each_instruction_successor(pc, instruction, |next| {
                work.push((next, out.clone()))
            });
        }
        Ok(())
    }

    fn instruction(
        &self,
        pc: u32,
        instruction: WideInstruction,
        starts: &[u32],
        out: &mut Out,
    ) -> Result<(), Refused> {
        let register = |register: Register| self.register(register);
        let target = |target: u32| starts.get(target as usize).copied();
        let frame = Frame {
            register: &register,
            this: self.site.this,
            result: self.site.result,
            continuation: *starts.last().ok_or(Refused::Row(pc))?,
            target: &target,
            completion: Completion::Elide {
                last: !self.reached_after(pc as usize),
            },
        };
        for part in into(instruction, &frame).ok_or(Refused::Row(pc))? {
            out.push(Some(pc), part);
        }
        Ok(())
    }
}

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
}

/// The caller instructions a callee `instruction` is in `frame`, the one rule every splicing tier applies: a
/// `Return` completes the call, an instruction that returns its result computes it and completes, `LoadThis` is
/// a move of `this`, a store through `this` one through its register, and anything else is renamed; `None`
/// where the instruction names a field no rename covers.
/// The callee instruction `plain` over the caller's registers, with `this` taken from the call's receiver.
fn this_or_renamed(plain: WideInstruction, frame: &Frame<'_>) -> Option<WideInstruction> {
    match plain.op() {
        Op::LoadThis => Some(WideInstruction::new(
            Op::Move,
            (frame.register)(plain.result_register()),
            frame.this,
            0,
            0,
        )),
        op => match this_store(op) {
            Some(store) => Some(WideInstruction::new(
                store,
                (frame.register)(plain.register_a()),
                frame.this,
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
    if instruction.op() == Op::Return {
        (instruction.result_flags() == 0).then_some(())?;
        complete(frame, (frame.register)(instruction.register_a()), &mut out);
        return Some(out);
    }
    let returning = returns_result(instruction);
    let plain = if returning {
        instruction.without_result_flags()
    } else {
        instruction
    };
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
    match (instruction.op() == Op::Return, returns_result(instruction)) {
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
        out.push(WideInstruction::new(Op::Move, frame.result, value, 0, 0));
    }
    if jumps {
        out.push(WideInstruction::new(Op::Jump, 0, 0, 0, frame.continuation));
    }
}

/// The store through a register that a store through `this` is (`SetThisField` → `SetField`).
fn this_store(op: Op) -> Option<Op> {
    match op {
        Op::SetThisField => Some(Op::SetField),
        Op::SetThisFieldStrict => Some(Op::SetFieldStrict),
        _ => None,
    }
}

/// The registers `instruction` reads: every register it names, but its result (field A, named first).
fn reads(instruction: WideInstruction) -> Vec<Register> {
    let named = std::cell::RefCell::new(Vec::new());
    let record = |register: Register| {
        named.borrow_mut().push(register);
        register
    };
    let _ = renamed(instruction, &record, 0, &|target| Some(target));
    let mut registers = named.into_inner();
    if instruction.defined_register().is_some() && !registers.is_empty() {
        registers.remove(0);
    }
    registers
}

/// `instruction` with each register `register` renames, a `this` field base made the `this`
/// register, and a jump target `target` renames; `None` for a field it cannot rename, or a
/// register with flags.
pub fn renamed(
    instruction: WideInstruction,
    register: &dyn Fn(Register) -> Register,
    this: Register,
    target: &dyn Fn(u32) -> Option<u32>,
) -> Option<WideInstruction> {
    let op = instruction.op();
    let a = renamed_field(op, InstructionField::A, instruction.a(), register, this)?;
    let b = renamed_field(op, InstructionField::B, instruction.b(), register, this)?;
    let c = renamed_field(op, InstructionField::C, instruction.c(), register, this)?;
    let imm = renamed_immediate(instruction, register, target)?;
    Some(WideInstruction::new(op, a, b, c, imm))
}

/// The raw value of one field of `op` with its registers renamed; `None` when the field cannot be renamed.
fn renamed_field(
    op: Op,
    field: InstructionField,
    raw: u16,
    register: &dyn Fn(Register) -> Register,
    this: Register,
) -> Option<u16> {
    Some(match op.field_layout(field) {
        FieldLayout::Unused
        | FieldLayout::BooleanFlag
        | FieldLayout::BinaryOperator
        | FieldLayout::CacheSiteIndex
        | FieldLayout::FieldLookupCacheSiteIndex => raw,
        FieldLayout::ResultRegister
        | FieldLayout::Register
        | FieldLayout::WriteRegister
        | FieldLayout::ReadWriteRegister => {
            (raw <= Operand::PAYLOAD_MASK).then_some(())?;
            register(raw)
        }
        FieldLayout::Operand | FieldLayout::NumericIndexOperand => {
            let operand = Operand(raw);
            match operand.kind()? {
                OperandKind::Register => Operand::register(register(operand.payload())).0,
                OperandKind::Constant => raw,
                OperandKind::Field | OperandKind::Local => return None,
            }
        }
        FieldLayout::FieldBase => {
            let base = FieldBase(raw);
            if base == FieldBase::THIS {
                FieldBase::register(this).0
            } else {
                FieldBase::register(register(base.register_index()?)).0
            }
        }
        _ => return None,
    })
}

/// The immediate of `instruction` with its jump target or call window renamed.
fn renamed_immediate(
    instruction: WideInstruction,
    register: &dyn Fn(Register) -> Register,
    target: &dyn Fn(u32) -> Option<u32>,
) -> Option<u32> {
    let op = instruction.op();
    Some(match op.immediate_role() {
        ImmediateRole::JumpTarget => target(instruction.imm())?,
        // A call's argument window renames as one block: each of its registers to the one after the base's rename.
        _ if crate::staged::calls(op) => {
            let imm = instruction.imm();
            let base = ImmediateLayout::call_window_base(imm);
            let count = ImmediateLayout::argument_count(imm);
            let renamed_base = register(base);
            (0..count)
                .all(|offset| register(base + offset) == renamed_base + offset)
                .then_some(())?;
            ImmediateLayout::call_immediate(
                renamed_base,
                count,
                ImmediateLayout::direct_eval(imm),
                ImmediateLayout::parameter_eval(imm),
            )
        }
        _ => instruction.imm(),
    })
}
