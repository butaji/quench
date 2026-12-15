//! Demanded bits, the backward half of the fact engine: what each value's readers observe of it. The forward solve
//! says what a value can be (`abstract_flow`); this says what must stay observable of it. Together they pick the
//! cheapest representation that is still exact: an int32 `+` or `-` whose every reader observes only its low 32 bits
//! (a bitwise operator, as in `(a + b) | 0`) is the wrapping int32 sum (`Overflow::Wrap`), held in an integer register
//! with no binary64 between it and its readers. The demand is `Solved::demand`, which `fold_all` computes after the
//! forward solve as a backward fold over its reached rows (`solved_fold::fold_backward`); this module decides eligibility
//! from it and the forward int32 proofs.
//!
//! Exactness: the exact sum of int32s is an integer far inside 2^53, so ToInt32 of it is its low 32 bits, and the low
//! 32 bits of a sum are the sum of its operands' low 32 bits. A chain of wrapping sums ending in a ToInt32 therefore
//! equals the exact computation's, and a value whose readers observe all of it never wraps.
use super::abstract_flow::Solved;
use super::abstract_frame::Snapshot;
use super::int32_facts::sums_exactly;
use super::program_set::ProgramSet;
use super::solved_fold::{RowAt, Reads, fold_backward, reads};
use super::NumberOperation;
use crate::bitset::{BitRows, BitSet, INLINE_WORDS, slot_bit, words_contain, words_for};
use crate::bytecode::{
    ControlEdge, Operand, Register, Successors, WideInstruction, instruction_successors, reachable_from,
};
use crate::compile::aot_facts::Blocks;
use quench_facts::held::Minted;
use quench_rows::RowRef;
use quench_rows::interpret::{M, Semantics};
use smallvec::SmallVec;
use std::marker::PhantomData;

/// The wrapping sums of one function's code and the reads that take their low 32 bits. Its fields are private: a backend
/// reaches them only through a `WrapProof` (`proof_at`).
#[derive(Clone, Debug, Default)]
pub struct Wraps {
    /// Each pc's: whether its instruction is a wrapping int32 sum.
    wrapping: BitSet,
    /// Each pc's registers it reads as a wrapping sum's int32 (every definition that reaches it wraps).
    low: BitRows,
    columns: Columns,
}

/// The proof about one pc of a function's code: whether its instruction is a wrapping int32 sum (`wraps`). Only
/// `Wraps::proof_at` makes one, so a backend wraps a sum only where the solve proved it. Linear: a plan names it by
/// ticket (`ProofTable`), and each query mints it fresh (`Minted`).
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub struct WrapProof {
    pc: usize,
    wrapping: bool,
}

impl Minted for WrapProof {
    fn fresh(&self) -> Self {
        Self { pc: self.pc, wrapping: self.wrapping }
    }
}

impl WrapProof {
    /// The pc the proof is about.
    pub fn pc(&self) -> usize {
        self.pc
    }

    /// Whether the instruction at the pc is a wrapping int32 sum, which is an `Overflow::Wrap`.
    pub fn wraps(&self) -> bool {
        self.wrapping
    }
}

impl Wraps {
    /// The proof at `pc`, where `pc` is in the code.
    pub fn proof_at(&self, pc: usize) -> Option<WrapProof> {
        (pc < self.wrapping.len()).then(|| WrapProof { pc, wrapping: self.wrapping.contains(pc) })
    }

    /// The proofs of the wrapping sums, by pc ascending.
    pub fn wrapping_proofs(&self) -> impl Iterator<Item = WrapProof> + '_ {
        self.wrapping.iter().map(|pc| WrapProof { pc, wrapping: true })
    }

    /// Whether the read of `register` at the proof's pc takes a wrapping sum's int32.
    pub fn reads_low(&self, proof: &WrapProof, register: Register) -> bool {
        self.columns
            .index(register)
            .is_some_and(|index| words_contain(self.low.row(proof.pc), index))
    }
}

/// The wrapping sums of `code` over `registers`: `operation(pc)` decodes an instruction's int32 Number operation,
/// `int32(pc, operand)` is the forward solve's proof that an operand holds an int32 before `pc`. A sum wraps where its
/// operands are int32s (proved, or wrapping sums' int32s) and `demands` (`Solved::demand`) says its readers observe
/// at most its low 32 bits.
pub fn wraps(
    code: &[WideInstruction],
    registers: usize,
    operation: impl Fn(usize) -> Option<NumberOperation>,
    int32: impl Fn(usize, Operand) -> bool,
    demands: &Demands,
) -> Wraps {
    // Greatest fixpoint: start with every eligible sum, including mutually
    // supporting chains and loops. Only an actual counterexample removes one.
    let mut points = Vec::new();
    let wrapping = BitSet::from_fn(code.len(), |pc| {
        let Some(operands) = sum(operation(pc)) else {
            return false;
        };
        if code[pc].split_return().1 || !low32_only(demands, pc, code[pc]) {
            return false;
        }
        if points.is_empty() {
            points = Point::graph(code);
        }
        points[pc].candidate(operands, |operand| int32(pc, operand))
    });
    if wrapping.iter().next().is_none() {
        return Wraps {
            wrapping,
            ..Wraps::default()
        };
    }
    Flow::new(code, registers, &points, wrapping).solve(&points)
}

/// Whether the readers of the value `instruction` defines at `pc` observe at most its low 32 bits: none of it
/// (`Unread`), or its int32 (`Low32`). A truth test (`Truthiness`) needs the exact sum, which a wrap changes.
fn low32_only(demands: &Demands, pc: usize, instruction: WideInstruction) -> bool {
    instruction
        .defined_register()
        .is_some_and(|register| matches!(demands.after(pc, register), Demand::Unread | Demand::Low32))
}

/// The operands of `operation` where it is a Number `+` or `-` (an increment or decrement too).
fn sum(operation: Option<NumberOperation>) -> Option<[Operand; 2]> {
    match operation? {
        NumberOperation::Arithmetic(arithmetic) if arithmetic.operation.is_additive() => {
            Some([arithmetic.left, arithmetic.right])
        }
        NumberOperation::IncDec(step) => Some([Operand::register(step.source); 2]),
        NumberOperation::Arithmetic { .. } |
        NumberOperation::Relation { .. } |
        NumberOperation::RelationValue { .. } |
        NumberOperation::Bitwise { .. } |
        NumberOperation::Remainder { .. } |
        NumberOperation::Unary { .. } |
        NumberOperation::BitwiseNot { .. } |
        NumberOperation::ToNumeric { .. } |
        NumberOperation::Math { .. } |
        NumberOperation::Extreme { .. } |
        NumberOperation::Imul { .. } |
        NumberOperation::IntCase { .. } => None,
    }
}

mod columns;
use columns::Columns;

/// Each point records only counterexamples. A register in `blocked` has a
/// reaching non-wrapping definition. The set grows, so a sum can lose
/// permission only once.
struct Flow {
    blocked: BitRows,
    reachable: BitSet,
    wrapping: BitSet,
    scratch: SmallVec<[u64; INLINE_WORDS]>,
    columns: Columns,
}

type Neighbors = SmallVec<[usize; 2]>;

struct Point {
    definition: Option<Register>,
    truncates: bool,
    /// Operands whose integer representation must come from a wrapping definition.
    required: Reads,
    next: Neighbors,
    previous: Neighbors,
}

impl Point {
    fn graph(code: &[WideInstruction]) -> Vec<Self> {
        let mut points: Vec<_> = code
            .iter()
            .enumerate()
            .map(|(pc, &instruction)| Self::new(pc, instruction, code.len()))
            .collect();
        for pc in 0..points.len() {
            for edge in 0..points[pc].next.len() {
                let target = points[pc].next[edge];
                points[target].previous.push(pc);
            }
        }
        points
    }

    fn new(pc: usize, instruction: WideInstruction, len: usize) -> Self {
        let truncates = reads(instruction).1;
        let mut next = instruction_successors(pc, instruction);
        next.retain(|target| *target < len);
        Self {
            definition: instruction.defined_register(),
            truncates,
            required: Reads::new(),
            next,
            previous: Neighbors::new(),
        }
    }

    fn candidate(&mut self, operands: [Operand; 2], known: impl Fn(Operand) -> bool) -> bool {
        for operand in operands {
            if !known(operand) {
                let Some(register) = operand.register_index() else {
                    return false;
                };
                self.required.push(register);
            }
        }
        self.definition.is_some()
    }
}

impl Flow {
    fn new(code: &[WideInstruction], registers: usize, points: &[Point], wrapping: BitSet) -> Self {
        let columns = Columns::new(registers, points, &wrapping);
        let width = columns.width;
        Self {
            blocked: BitRows::new(code.len(), width),
            reachable: reachable_from(code, [0]),
            wrapping,
            scratch: smallvec::smallvec![0; words_for(width)],
            columns,
        }
    }

    fn rejects(&self, pc: usize, point: &Point) -> bool {
        point.required.iter().any(|&r| {
            !self.reachable.contains(pc)
                || self
                    .columns
                    .index(r)
                    .is_none_or(|column| words_contain(self.blocked.row(pc), column))
        })
    }

    fn forward(&mut self, pc: usize, point: &Point, work: &mut BitSet) {
        if !self.reachable.contains(pc) {
            return;
        }
        self.scratch.copy_from_slice(self.blocked.row(pc));
        if let Some(column) = point.definition.and_then(|r| self.columns.index(r)) {
            let (word, bit) = slot_bit(column);
            if self.wrapping.contains(pc) {
                self.scratch[word] &= !bit;
            } else {
                self.scratch[word] |= bit;
            }
        }
        for &target in &point.next {
            if self.blocked.join(target, &self.scratch) {
                work.insert(target);
            }
        }
    }

    fn solve(mut self, points: &[Point]) -> Wraps {
        // At entry no register was produced by a wrapping sum.
        self.blocked.row_mut(0).fill(u64::MAX);
        // Losing permission changes only the forward transfer from that sum, which runs again in the same visit.
        crate::dataflow::propagate(BitSet::from_fn(points.len(), |_| true), |pc, work| {
            let point = &points[pc];
            if self.wrapping.contains(pc) && self.rejects(pc, point) {
                self.wrapping.remove(pc);
            }
            self.forward(pc, point, work);
        });
        for (pc, point) in points.iter().enumerate() {
            let row = self.blocked.row_mut(pc);
            if self.reachable.contains(pc) && (point.truncates || self.wrapping.contains(pc)) {
                row.iter_mut().for_each(|word| *word = !*word);
            } else {
                row.fill(0);
            }
        }
        Wraps {
            wrapping: self.wrapping,
            low: self.blocked,
            columns: self.columns,
        }
    }
}

/// What the readers of one value observe of it, from nothing to all of it: `Unread` (the value is dead), `Truthiness` (only
/// its truthiness is read, by a coercive ToBoolean or branch), `Low32` (only its low 32 bits are read, by a bitwise operator's
/// ToInt32), or `Whole`. The readers of a value join: it is observed as the most demanding of them. Truthiness and Low32
/// are incomparable (a truth test needs the exact value, a bitwise read only its low bits), so together they are Whole.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Demand {
    #[default]
    Unread,
    Truthiness,
    Low32,
    Whole,
}

impl Demand {
    pub fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::Truthiness, Self::Low32) | (Self::Low32, Self::Truthiness) => Self::Whole,
            _ => self.max(other),
        }
    }
}

/// The demand on each register's value after each instruction of one function (`Solved::demand`), and the demand the
/// reads of each instruction place before it: the backward fold's state (`Settle`).
#[derive(Clone, Debug, Default)]
pub struct Demands {
    registers: usize,
    /// Row `pc` holds each register's demand after `pc`, one `Demand` per register.
    levels: Vec<Demand>,
    /// Row `pc` holds each register's demand before `pc`, one `Demand` per register.
    entries: Vec<Demand>,
}

impl Demands {
    /// What the readers of `register` observe of the value it holds after `pc`. A position past the code observes it whole.
    pub fn after(&self, pc: usize, register: Register) -> Demand {
        let index = usize::from(register);
        if index >= self.registers {
            return Demand::Whole;
        }
        self.levels
            .get(pc * self.registers + index)
            .copied()
            .unwrap_or(Demand::Whole)
    }

    /// The least state the backward fold starts from: no reader observes anything yet. A row no path reaches is never
    /// folded, so it observes its value whole: dead code never observes exactness, and this keeps it from wrapping.
    fn unread(registers: usize, before: &[Option<Snapshot>]) -> Self {
        let row = |reached: &Option<Snapshot>| match reached.is_some() {
            true => Demand::Unread,
            false => Demand::Whole,
        };
        let levels: Vec<Demand> = before.iter().flat_map(|reached| vec![row(reached); registers]).collect();
        Self {
            registers,
            entries: levels.clone(),
            levels,
        }
    }

    /// Every reader observes its value whole, which a body with a handler does at every instruction it covers.
    fn whole(registers: usize, len: usize) -> Self {
        Self { registers, levels: vec![Demand::Whole; len * registers], entries: Vec::new() }
    }
}

/// The demand on every register after each instruction of `body`, the least solution of the backward equations (a
/// register's demand after an instruction is the join of what its successors read of it before them). `set` is the
/// program the body belongs to. Its `handled` bodies are whole, since a handler may read any register at any instruction
/// it covers. The int32 and exact-integer proofs the sums need are the forward solve's frames (`RowAt::before`).
pub fn of(set: &ProgramSet<'_>, body: &Solved) -> Demands {
    let registers = usize::from(set.record(body.source).registers);
    let len = body.before.len();
    if handled(set, body) {
        return Demands::whole(registers, len);
    }
    let start = Settled { demands: Demands::unread(registers, &body.before), changed: false };
    fold_backward(set, body, &Settle::default(), start, Settled::take_change).demands
}

/// Computes the demand of every body of `solved` (`Solved::demand`): the backward half of a closed solve, run after its
/// forward solve (`closed_world::solve`).
pub fn fold_all(set: &ProgramSet<'_>, solved: &mut [Option<Solved>]) {
    for body in solved.iter_mut().flatten() {
        let demand = of(set, body);
        body.demand = demand;
    }
}

/// Whether the body has a handler: its blocks name the handler edges.
fn handled(set: &ProgramSet<'_>, body: &Solved) -> bool {
    let function = set.record(body.source);
    let code: Vec<WideInstruction> = function.instructions().collect();
    let successors = Successors::of(function, &code);
    let blocks = Blocks::of(&successors, code.len());
    blocks.kinds.iter().flatten().any(|kind| *kind == ControlEdge::Handler)
}

/// The fold's state: the demands so far, and whether the sweep that ran last moved any of them (`changed`, which
/// `take_change` reads and resets, so each sweep reports its own change).
struct Settled {
    demands: Demands,
    changed: bool,
}

impl Settled {
    /// Whether the sweep just run changed a demand. Resets the report, so the next sweep starts clean.
    fn take_change(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
}

/// The backward semantics over `Settled`. A row's demand after it is what its successors observe of the value before
/// them, and its demand before it is what its own reads observe, joined with what passes through it.
#[derive(Default)]
struct Settle<'a>(PhantomData<&'a ()>);

impl<'a> Semantics for Settle<'a> {
    type State = Settled;
    type Event = RowAt<'a>;

    fn step(&self, _: RowRef, mut settled: Settled, at: RowAt<'a>) -> M<Settled> {
        settle(&mut settled, &at);
        M::pure(settled)
    }
}

/// Recomputes the row `at`'s demands in `settled`: after it from its successors' entries, then before it from its reads.
fn settle(settled: &mut Settled, at: &RowAt<'_>) {
    let registers = settled.demands.registers;
    let base = at.pc * registers;
    let returned = at.decoded.returned.map(usize::from);
    for register in 0..registers {
        let demand = match returned == Some(register) {
            true => Demand::Whole,
            false => at.decoded.next.iter().fold(Demand::Unread, |joined, &next| {
                joined.join(settled.demands.entries[next * registers + register])
            }),
        };
        put(&mut settled.changed, &mut settled.demands.levels[base + register], demand);
    }
    let after = settled.demands.levels[base..base + registers].to_vec();
    for register in 0..registers {
        let demand = before(at, &after, register);
        put(&mut settled.changed, &mut settled.demands.entries[base + register], demand);
    }
}

/// Writes `demand` into `slot`, noting in `changed` that it moved.
fn put(changed: &mut bool, slot: &mut Demand, demand: Demand) {
    if *slot != demand {
        *slot = demand;
        *changed = true;
    }
}

/// The demand on `register` before the row `at`, given the demands `after` it, one per register: what the row's reads
/// observe of it, joined with what passes through unless the row defines it.
fn before(at: &RowAt<'_>, after: &[Demand], register: usize) -> Demand {
    let read = read_demand(at, after, reads_of(at, register));
    let passed = match at.decoded.defined.map(usize::from) == Some(register) {
        true => Demand::Unread,
        false => after[register],
    };
    read.join(passed)
}

/// The demand the row's reads place on `register`. A coercive truth test reads only truthiness, a bitwise operator's
/// operands are read as their low 32 bits, and any other read is whole. Unread where the row reads no such register.
fn reads_of(at: &RowAt<'_>, register: usize) -> Demand {
    match (at.decoded.tested, &at.decoded.reads) {
        (Some(tested), _) => match usize::from(tested) == register {
            true => Demand::Truthiness,
            false => Demand::Unread,
        },
        (None, None) => Demand::Whole,
        (None, Some(reads)) => {
            let demand = match at.decoded.truncates {
                true => Demand::Low32,
                false => Demand::Whole,
            };
            match reads.iter().any(|&read| usize::from(read) == register) {
                true => demand,
                false => Demand::Unread,
            }
        }
    }
}

/// The demand a read places on its operand, given the demands `after` the row. An exact sum's operand observes what its
/// result does where that is Unread or Low32, and the whole value otherwise, since a truth test or a whole read of the
/// result needs the exact sum. Every other read keeps `demand`. This is monotone in `after`, as the fixpoint needs.
fn read_demand(at: &RowAt<'_>, after: &[Demand], demand: Demand) -> Demand {
    if !exact_sum(at) {
        return demand;
    }
    let result = at
        .decoded
        .defined
        .map(usize::from)
        .and_then(|defined| after.get(defined))
        .copied()
        .unwrap_or(Demand::Whole);
    match result {
        Demand::Unread | Demand::Low32 => result,
        Demand::Truthiness | Demand::Whole => demand,
    }
}

/// Whether the row is a Number `+`, `-`, `++` or `--` whose operands are all exact integers: its result is then exact,
/// so ToInt32 of it is the low 32 bits of its operands' sum, which its operands' low 32 bits determine.
fn exact_sum(at: &RowAt<'_>) -> bool {
    sum(at.decoded.number).is_some_and(|operands| operands.into_iter().all(|operand| exact_operand(at, operand)))
}

/// Whether `operand` is an exact integer before the row: a register the solve proved one (its frame's type sums exactly),
/// or a constant whose type is one.
fn exact_operand(at: &RowAt<'_>, operand: Operand) -> bool {
    match (operand.register_index(), operand.constant_index()) {
        (Some(register), _) => at
            .before
            .slots
            .get(usize::from(register))
            .is_some_and(|slot| sums_exactly(slot.ty)),
        (None, Some(index)) => at
            .context
            .constant(usize::from(index))
            .is_some_and(|constant| sums_exactly(constant.ty)),
        (None, None) => false,
    }
}
