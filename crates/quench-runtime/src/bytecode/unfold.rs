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
use super::{FieldBase, FieldLayout, Function, ImmediateLayout, ImmediateRole, InstructionField, Op, Operand, OperandKind, Register, WideInstruction};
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
    let home = |argument: u16| function.parameter_registers.map(|base| base + argument).or_else(|| function.promoted_register(argument));
    (0..function.params).filter_map(|argument| home(argument).map(|home| (argument, home))).collect()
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
    u16::try_from(u32::from(site.base) + u32::from(callee.registers)).ok().filter(|top| *top <= super::REGISTER_MASK).ok_or(Refused::Registers)?;
    let written: Vec<Register> = live_code(code, &reached).flat_map(|(_, instruction)| instruction.written_registers()).collect();
    let (copied, aliased): (Vec<_>, Vec<_>) = homes.iter().partition(|(_, home)| written.contains(home));
    let aliases: Vec<(Register, Register)> = aliased.iter().map(|(argument, home)| (*home, site.window + argument)).collect();
    let unfolding = Unfolding { site, base: site.base, aliases, reached, len: code.len() };
    unfolding.initialized(code, homes, callee.registers)?;
    let starts = unfolding.starts(code, copied.len() as u32);
    let mut out = Out::default();
    for (argument, home) in &copied {
        out.push(None, WideInstruction::new(Op::Move, site.base + home, site.window + argument, 0, 0));
    }
    for (pc, instruction) in live_code(code, &unfolding.reached) {
        unfolding.instruction(pc as u32, instruction, &starts, &mut out)?;
    }
    Ok(Unfolded { code: out.code, origin: out.origin, aliases: unfolding.aliases, registers: callee.registers })
}

/// The reached instructions of `code`, with their pcs.
fn live_code<'a>(code: &'a [WideInstruction], reached: &'a BitSet) -> impl Iterator<Item = (usize, WideInstruction)> + 'a {
    code.iter().copied().enumerate().filter(|(pc, _)| reached.contains(*pc))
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
        self.aliases.iter().find(|(home, _)| *home == register).map_or(self.base + register, |(_, argument)| *argument)
    }

    /// Whether control reaches a callee instruction after `pc`.
    fn reached_after(&self, pc: usize) -> bool {
        (pc + 1..self.len).any(|later| self.reached.contains(later))
    }

    /// How many instructions completing with `value` at `pc` takes: a move unless it is the result, a jump unless last.
    fn completion(&self, pc: usize, value: Register) -> u32 {
        u32::from(self.register(value) != self.site.result) + u32::from(self.reached_after(pc))
    }

    /// The local index each callee pc starts at, after `leading` copies, and the end.
    fn starts(&self, code: &[WideInstruction], leading: u32) -> Vec<u32> {
        let mut at = leading;
        let mut starts = Vec::with_capacity(code.len() + 1);
        for (pc, instruction) in code.iter().enumerate() {
            starts.push(at);
            at += match (self.reached.contains(pc), is_return(*instruction), returns_result(*instruction)) {
                (false, ..) => 0,
                (true, true, _) => self.completion(pc, instruction.register_a()),
                (true, false, true) => 1 + self.completion(pc, instruction.result_register()),
                (true, false, false) => 1,
            };
        }
        starts.push(at);
        starts
    }

    /// Refuses a callee that reads a register some path from its entry has not written (the call writes the parameter homes).
    fn initialized(&self, code: &[WideInstruction], homes: &[(u16, Register)], registers: u16) -> Result<(), Refused> {
        let size = usize::from(registers);
        let entry: Vec<bool> = (0..size).map(|register| !homes.iter().any(|(_, home)| usize::from(*home) == register)).collect();
        let mut unwritten: Vec<Option<Vec<bool>>> = vec![None; code.len()];
        let mut work = vec![(0usize, entry)];
        while let Some((pc, incoming)) = work.pop() {
            let Some(instruction) = code.get(pc).copied() else { continue };
            let merged: Vec<bool> = match &unwritten[pc] {
                Some(known) if incoming.iter().zip(known).all(|(new, old)| !new || *old) => continue,
                Some(known) => known.iter().zip(&incoming).map(|(old, new)| *old || *new).collect(),
                None => incoming,
            };
            if reads(instruction).into_iter().any(|register| merged.get(usize::from(register)).copied().unwrap_or(true)) {
                return Err(Refused::Uninitialized);
            }
            let mut out = merged.clone();
            for register in instruction.written_registers() { if let Some(slot) = out.get_mut(usize::from(register)) { *slot = false; } }
            unwritten[pc] = Some(merged);
            super::for_each_instruction_successor(pc, instruction, |next| work.push((next, out.clone())));
        }
        Ok(())
    }

    fn instruction(&self, pc: u32, instruction: WideInstruction, starts: &[u32], out: &mut Out) -> Result<(), Refused> {
        let target = |target: u32| starts.get(target as usize).copied();
        let origin = Some(pc);
        if is_return(instruction) {
            return self.complete(pc, instruction.register_a(), starts, out).ok_or(Refused::Row(pc));
        }
        if instruction.op() == Op::Return {
            return Err(Refused::Row(pc));
        }
        let returning = returns_result(instruction);
        let plain = if returning { instruction.without_result_flags() } else { instruction };
        let renamed = match plain.op() {
            Op::LoadThis => WideInstruction::new(Op::Move, self.register(plain.result_register()), self.site.this, 0, 0),
            op if this_store(op).is_some() => {
                let op = this_store(op).ok_or(Refused::Row(pc))?;
                WideInstruction::new(op, self.register(plain.register_a()), self.site.this, plain.c(), plain.imm())
            }
            _ => renamed(plain, &|register| self.register(register), self.site.this, &target).ok_or(Refused::Row(pc))?,
        };
        out.push(origin, renamed);
        if returning {
            self.complete(pc, instruction.result_register(), starts, out).ok_or(Refused::Row(pc))?;
        }
        Ok(())
    }

    /// The call completes with `value`: moved to the result, then past the rest unless `pc` is last.
    fn complete(&self, pc: u32, value: Register, starts: &[u32], out: &mut Out) -> Option<()> {
        let value = self.register(value);
        if value != self.site.result {
            out.push(Some(pc), WideInstruction::new(Op::Move, self.site.result, value, 0, 0));
        }
        if self.reached_after(pc as usize) {
            out.push(Some(pc), WideInstruction::new(Op::Jump, 0, 0, 0, *starts.last()?));
        }
        Some(())
    }
}

fn is_return(instruction: WideInstruction) -> bool {
    instruction.op() == Op::Return && instruction.result_flags() == 0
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
    let record = |register: Register| { named.borrow_mut().push(register); register };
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
    let rename = |field: InstructionField, raw: u16| -> Option<u16> {
        Some(match op.field_layout(field) {
            FieldLayout::Unused | FieldLayout::BooleanFlag | FieldLayout::BinaryOperator | FieldLayout::CacheSiteIndex | FieldLayout::FieldLookupCacheSiteIndex => raw,
            FieldLayout::ResultRegister | FieldLayout::Register | FieldLayout::WriteRegister | FieldLayout::ReadWriteRegister => {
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
                if base == FieldBase::THIS { FieldBase::register(this).0 } else { FieldBase::register(register(base.register_index()?)).0 }
            }
            _ => return None,
        })
    };
    let a = rename(InstructionField::A, instruction.a())?;
    let b = rename(InstructionField::B, instruction.b())?;
    let c = rename(InstructionField::C, instruction.c())?;
    let imm = match op.immediate_role() {
        ImmediateRole::JumpTarget => target(instruction.imm())?,
        // A call's argument window renames as one block: each of its registers to the one after the base's rename.
        _ if crate::staged::calls(op) => {
            let imm = instruction.imm();
            let base = ImmediateLayout::call_window_base(imm);
            let count = ImmediateLayout::argument_count(imm);
            let renamed_base = register(base);
            (0..count).all(|offset| register(base + offset) == renamed_base + offset).then_some(())?;
            ImmediateLayout::call_immediate(renamed_base, count, ImmediateLayout::direct_eval(imm), ImmediateLayout::parameter_eval(imm))
        }
        _ => instruction.imm(),
    };
    Some(WideInstruction::new(op, a, b, c, imm))
}
