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
use crate::bytecode::Atom;
use super::{
    Algebra, FieldBase, FieldLayout, Function, ImmediateLayout, ImmediateRole, InstructionField,
    Op, Operand, PcEdges, Register, Successors, WideInstruction, fold_code,
};
use crate::bitset::BitSet;
use crate::dataflow::{self, Dataflow};

mod renames;

/// A call site as the unfolding needs it.
#[derive(Clone, Copy, Debug)]
pub struct UnfoldSite {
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
pub use renames::renamed;

/// The register each parameter is passed to, as (argument index, home register).
pub fn parameter_homes(function: &Function) -> Vec<(u16, Register)> {
    let home = |argument: u16| {
        function
            .parameter_registers
            .map(|base| base.offset(argument))
            .or_else(|| function.promoted_register(argument))
    };
    (0..function.params)
        .filter_map(|argument| home(argument).map(|home| (argument, home)))
        .collect()
}

/// `instruction`, a capture read whose result no flag returns, as the load of program constant `constant`: the read of
/// a binding every store fills with that one constant, a fact the caller proved of the closed program (Ershov: a
/// Static read is the row's constant). `None` for any other instruction.
pub fn constant_capture(instruction: WideInstruction, constant: u32) -> Option<WideInstruction> {
    (instruction.op().traits().has(super::Traits::CAPTURE_LOAD) && instruction.result_flags() == 0)
        .then(|| WideInstruction::new(Op::LoadConst, instruction.result_register().raw(), 0, 0, constant))
}

/// The load of program constant `constant` into `register`: an unrolled iteration sets its counter with it, so each
/// read of the counter in the iteration is a constant there.
pub fn constant_load(register: Register, constant: u32) -> WideInstruction {
    WideInstruction::new(Op::LoadConst, register.raw(), 0, 0, constant)
}

/// The array of the `count` program constants from `constant` on into `result`: a call the build folded to them.
pub fn constant_array(result: Register, count: u16, constant: u32) -> WideInstruction {
    WideInstruction::new(Op::MakeConstArray, result.raw(), count, 0, constant)
}

/// The read of field `atom` of the object in register `base` into `result`: a keyed read whose key the caller proved
/// to be that atom's name.
pub fn named_read(result: Register, base: Register, atom: Atom) -> WideInstruction {
    WideInstruction::new(Op::GetField, result.raw(), FieldBase::register(base).0, 0, atom.raw())
}

/// The store of register `value` into field `atom` of the object in register `object`: a keyed store whose key the
/// caller proved to be that atom's name.
pub fn named_store(value: Register, object: Register, atom: Atom) -> WideInstruction {
    WideInstruction::new(Op::SetField, value.raw(), object.raw(), 0, atom.raw())
}

/// `instruction`, a closure's making, as the making of a closure of `function`: the same closure of a copy of its
/// function (a maker specialized to one site makes its own copy of each closure it makes). `None` for any other
/// instruction.
pub fn closure_of(instruction: WideInstruction, function: u32) -> Option<WideInstruction> {
    (instruction.op().immediate_role() == ImmediateRole::ClosureFunctionIndex).then(|| {
        let mut copy = instruction;
        copy.set_imm(function);
        copy
    })
}

/// Whether `instruction` returns its result from the frame as it computes it.
pub fn returns_result(instruction: WideInstruction) -> bool {
    instruction.split_return().1
}

/// A callee as the unfolding reads it: its instructions, registers and parameter homes (`parameter_homes`).
#[derive(Clone, Copy)]
pub struct Body<'a> {
    pub code: &'a [WideInstruction],
    pub registers: u16,
    pub homes: &'a [(u16, Register)],
}

/// `callee` unfolded at `site`.
pub fn unfold(callee: Body<'_>, site: UnfoldSite) -> Result<Unfolded, Refused> {
    let (code, homes) = (callee.code, callee.homes);
    let reached = super::reachable_from(code, [0]);
    if homes.iter().any(|(argument, _)| *argument >= site.argc) {
        return Err(Refused::Arguments);
    }
    u16::try_from(u32::from(site.base.raw()) + u32::from(callee.registers))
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
            crate::staged::meaning::move_instruction(
                site.base.offset(home.raw()),
                site.window.offset(*argument),
            ),
        );
    }
    let emitted = fold_code(
        code,
        Emit {
            unfolding: &unfolding,
            starts: &starts,
            out,
            failed: None,
        },
    )?;
    Ok(Unfolded {
        code: emitted.code,
        origin: emitted.origin,
        aliases: unfolding.aliases,
        registers: callee.registers,
    })
}

/// Splits the parameter homes into those the callee writes, which are copied into the window
/// first, and those it never writes, which are read in place from their argument register.
fn split_parameters<'h>(
    site: UnfoldSite,
    homes: &'h [(u16, Register)],
    written: &[Register],
) -> (Vec<&'h (u16, Register)>, Vec<(Register, Register)>) {
    let (copied, aliased): (Vec<&'h (u16, Register)>, Vec<&'h (u16, Register)>) =
        homes.iter().partition(|(_, home)| written.contains(home));
    let aliases: Vec<(Register, Register)> = aliased
        .iter()
        .map(|(argument, home)| (*home, site.window.offset(*argument)))
        .collect();
    (copied, aliases)
}

/// The registers some path from a callee's entry has not written yet, as `Unfolding::initialized`
/// reads them: a may-analysis, so paths join by union.
struct Unwritten<'a> {
    code: &'a [WideInstruction],
    edges: PcEdges,
    entry: BitSet,
}

impl Dataflow for Unwritten<'_> {
    type State = BitSet;

    fn blocks(&self) -> usize {
        self.edges.blocks()
    }

    fn edges(&self, pc: usize) -> &[usize] {
        self.edges.of_pc(pc)
    }

    fn entry_state(&self, pc: usize) -> Option<BitSet> {
        (pc == 0).then(|| self.entry.clone())
    }

    fn join(&self, into: &mut BitSet, incoming: &BitSet) -> bool {
        into.union_with(incoming)
    }

    fn transfer(&mut self, pc: usize, before: &BitSet) -> BitSet {
        unwritten_after(before, self.code[pc])
    }
}

/// The emission of the reached callee instructions at their starts, as a fold algebra: a
/// parameter copy comes first in `out`, and the first instruction that refuses ends it.
struct Emit<'a> {
    unfolding: &'a Unfolding,
    starts: &'a [u32],
    out: Out,
    failed: Option<Refused>,
}

impl Algebra for Emit<'_> {
    type Out = Result<Out, Refused>;

    fn instr(&mut self, pc: usize, instruction: WideInstruction) {
        if self.failed.is_some() || !self.unfolding.reached.contains(pc) {
            return;
        }
        if let Err(refused) =
            self.unfolding
                .instruction(pc as u32, instruction, self.starts, &mut self.out)
        {
            self.failed = Some(refused);
        }
    }

    fn finish(self) -> Self::Out {
        match self.failed {
            Some(refused) => Err(refused),
            None => Ok(self.out),
        }
    }
}

/// The local index each callee pc starts at, as a fold algebra: the instruction's length is
/// added after its start only where control reaches it.
struct Starts<'a> {
    unfolding: &'a Unfolding,
    at: u32,
    starts: Vec<u32>,
}

impl Algebra for Starts<'_> {
    type Out = Vec<u32>;

    fn instr(&mut self, pc: usize, instruction: WideInstruction) {
        self.starts.push(self.at);
        if self.unfolding.reached.contains(pc) {
            self.at += self.unfolding.length_at(pc, instruction);
        }
    }

    fn finish(mut self) -> Vec<u32> {
        self.starts.push(self.at);
        self.starts
    }
}

/// The registers unwritten after `instruction` runs from the unwritten set `merged`.
fn unwritten_after(merged: &BitSet, instruction: WideInstruction) -> BitSet {
    let mut out = merged.clone();
    for register in instruction.written_registers() {
        out.remove(register.index());
    }
    out
}

/// The registers the reached instructions of `code` write.
fn live_written_registers(code: &[WideInstruction], reached: &BitSet) -> Vec<Register> {
    live_code(code, reached)
        // A fused return writes a temporary after unfolding. Never alias that
        // destination to the caller's original argument.
        .flat_map(|(_, instruction)| instruction.split_return().0.written_registers())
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
    site: UnfoldSite,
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
            .map_or_else(|| self.base.offset(register.raw()), |(_, argument)| *argument)
    }

    /// Whether control reaches a callee instruction after `pc`.
    fn reached_after(&self, pc: usize) -> bool {
        (pc + 1..self.len).any(|later| self.reached.contains(later))
    }

    /// The local instructions the reached callee instruction at `pc` takes, its completion included.
    fn length_at(&self, pc: usize, instruction: WideInstruction) -> u32 {
        let a_is_register =
            instruction.op().field_layout(InstructionField::A) == FieldLayout::Register;
        let value = if a_is_register {
            instruction.register_a()
        } else {
            Register::from_raw(instruction.a() & super::REGISTER_MASK)
        };
        length(
            instruction,
            Completion::Elide {
                last: !self.reached_after(pc),
            },
            self.register(value) == self.site.result,
        )
    }

    /// The local index each callee pc starts at, after `leading` copies, and the end.
    fn starts(&self, code: &[WideInstruction], leading: u32) -> Vec<u32> {
        fold_code(
            code,
            Starts {
                unfolding: self,
                at: leading,
                starts: Vec::with_capacity(code.len() + 1),
            },
        )
    }

    /// Refuses a callee that reads a register some path from its entry has not written (the call writes the parameter homes).
    fn initialized(
        &self,
        code: &[WideInstruction],
        homes: &[(u16, Register)],
        registers: u16,
    ) -> Result<(), Refused> {
        let size = usize::from(registers);
        let entry = BitSet::from_fn(size, |register| {
            !homes.iter().any(|(_, home)| home.index() == register)
        });
        let mut flow = Unwritten {
            code,
            edges: PcEdges::of(&Successors::plain(code), code.len()),
            entry,
        };
        let unwritten = dataflow::solve(&mut flow);
        let refused = code.iter().zip(&unwritten).any(|(instruction, merged)| {
            merged.as_ref().is_some_and(|merged| {
                reads(*instruction).into_iter().any(|register| {
                    let index = register.index();
                    index >= merged.len() || merged.contains(index)
                })
            })
        });
        if refused {
            return Err(Refused::Uninitialized);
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
        (instruction.result_flags() == 0 && !instruction.returns_no_values()).then_some(())?;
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

/// The store through a register that a store through `this` is (`SetThisField` → `SetField`).
fn this_store(op: Op) -> Option<Op> {
    match op {
        Op::SetThisField => Some(Op::SetField),
        Op::SetThisFieldStrict => Some(Op::SetFieldStrict),
        _ => None,
    }
}

/// The registers `instruction` reads (`read_registers`), as far as the renamer names them.
fn reads(instruction: WideInstruction) -> Vec<Register> {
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
    renamed(instruction, &record, Register::from_raw(0), &|target| Some(target)).is_some()
}
