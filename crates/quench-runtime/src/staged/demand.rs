//! Demanded bits, the backward half of the fact engine: what each value's readers observe of it. The forward solve
//! says what a value can be (`abstract_flow`); this says what must stay observable of it. Together they pick the
//! cheapest representation that is still exact: an int32 `+` or `-` whose every reader observes only its low 32 bits
//! (a bitwise operator, as in `(a + b) | 0`) is the wrapping int32 sum (`Overflow::Wrap`), held in an integer register
//! with no binary64 between it and its readers. The demand is `Solved::demand`'s (`demands`); this module decides
//! eligibility from it and the forward int32 proofs.
//!
//! Exactness: the exact sum of int32s is an integer far inside 2^53, so ToInt32 of it is its low 32 bits, and the low
//! 32 bits of a sum are the sum of its operands' low 32 bits. A chain of wrapping sums ending in a ToInt32 therefore
//! equals the exact computation's, and a value whose readers observe all of it never wraps.
use super::int32_facts::{Int32Facts, sums_exactly};
use quench_facts::held::Minted;
use super::{DecodeContext, NumberOperation, Operation, TruthRule};
use crate::bitset::{BitRows, BitSet, INLINE_WORDS, slot_bit, words_contain, words_for};
use crate::bytecode::unfold::visit_reads;
use crate::bytecode::{
    ImmediateRole, Operand, Register, WideInstruction, instruction_successors, reachable_from,
};
use smallvec::SmallVec;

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

/// Decode the reads once. Only a bitwise operation truncates unconditionally.
/// A reader whose registers the renamer cannot name observes the entire frame.
fn reads(instruction: WideInstruction) -> (Option<Reads>, bool) {
    if instruction.op().immediate_role() != ImmediateRole::BinaryOperator {
        let mut reads = Reads::new();
        let complete = visit_reads(instruction, &mut |register| reads.push(register));
        return (complete.then_some(reads), false);
    }
    let (left, right) = (instruction.operand_b(), instruction.operand_c());
    let operation = super::numeric::binary_operation(
        instruction.binary_operator(),
        instruction.result_register(),
        left,
        right,
    );
    let registers = [left, right]
        .into_iter()
        .filter_map(Operand::register_index)
        .collect();
    (
        Some(registers),
        matches!(operation, Some(NumberOperation::Bitwise(_))),
    )
}

/// Only a candidate destination can ever supply a wrapping definition.
/// Rank in the initial set is stable as counterexamples remove candidates.
/// Keep direct indices if compression would save no matrix words.
#[derive(Clone, Debug, Default)]
struct Columns {
    width: usize,
    groups: SmallVec<[(u64, usize); INLINE_WORDS]>,
}

impl Columns {
    fn new(registers: usize, points: &[Point], wrapping: &BitSet) -> Self {
        let words = words_for(registers);
        let direct = Self {
            width: registers,
            groups: SmallVec::new(),
        };
        if words <= 1 {
            return direct;
        }
        let mut groups: SmallVec<[(u64, usize); INLINE_WORDS]> = smallvec::smallvec![(0_u64, 0); words];
        for pc in wrapping.iter() {
            let register = points[pc].definition.expect("candidate has a destination");
            let (word, bit) = slot_bit(register.index());
            groups[word].0 |= bit;
        }
        let mut width = 0;
        for (mask, first) in &mut groups {
            *first = width;
            width += mask.count_ones() as usize;
        }
        if words_for(width) == words {
            direct
        } else {
            Self { width, groups }
        }
    }

    fn index(&self, register: Register) -> Option<usize> {
        let index = register.index();
        if self.groups.is_empty() {
            return (index < self.width).then_some(index);
        }
        let (word, bit) = slot_bit(index);
        let &(mask, first) = self.groups.get(word)?;
        (mask & bit != 0).then(|| first + (mask & (bit - 1)).count_ones() as usize)
    }
}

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
type Reads = SmallVec<[Register; 2]>;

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

/// The demand on each register's value after each instruction of one function (`Solved::demand`).
#[derive(Clone, Debug, Default)]
pub struct Demands {
    registers: usize,
    /// Row `pc` holds each register's demand after `pc`, one `Demand` per register.
    levels: Vec<Demand>,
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
}

/// The reads of one instruction: each register it reads with the demand its read places on the value.
type Demanded = SmallVec<[(usize, Demand); 2]>;

/// What one instruction reads and defines, as register indices, with its successors.
struct Uses {
    /// The reads, or `None` where they are unknown: every register is then read whole.
    reads: Option<Demanded>,
    defined: Option<usize>,
    /// The register a returning instruction hands to its caller, which observes it whole.
    returned: Option<usize>,
    /// Whether the instruction is a sum of exact integers (`exact_sum`): its operands then observe what its result does.
    exact_sum: bool,
    next: Neighbors,
}

impl Uses {
    fn of(pc: usize, instruction: WideInstruction, len: usize, context: DecodeContext<'_>, facts: &Int32Facts) -> Self {
        let mut next = instruction_successors(pc, instruction);
        next.retain(|target| *target < len);
        let defined = instruction.defined_register().map(usize::from);
        Self {
            reads: demanded(instruction, context),
            defined,
            returned: defined.filter(|_| instruction.split_return().1),
            exact_sum: exact_sum(pc, instruction, context, facts),
            next,
        }
    }
}

/// Whether `instruction` at `pc` is a Number `+`, `-`, `++` or `--` whose operands are all exact integers: its result is
/// then exact, so ToInt32 of it is the low 32 bits of its operands' sum, which its operands' low 32 bits determine.
fn exact_sum(pc: usize, instruction: WideInstruction, context: DecodeContext<'_>, facts: &Int32Facts) -> bool {
    sum(Operation::number_of(instruction))
        .is_some_and(|operands| operands.into_iter().all(|operand| exact_operand(pc, operand, context, facts)))
}

/// Whether `operand` at `pc` is an exact integer: a register the forward solve proves one (`Int32Facts::exact_integer`), or
/// a constant whose type is one.
fn exact_operand(pc: usize, operand: Operand, context: DecodeContext<'_>, facts: &Int32Facts) -> bool {
    match (operand.register_index(), operand.constant_index()) {
        (Some(register), _) => facts.exact_integer(pc, usize::from(register)),
        (None, Some(index)) => context.constant(usize::from(index)).is_some_and(|c| sums_exactly(c.ty)),
        (None, None) => false,
    }
}

/// The reads of `instruction` with the demand each places on its value. A coercive truth test reads only truthiness, a
/// bitwise operator's operands are read as their low 32 bits, and any other read is whole.
fn demanded(instruction: WideInstruction, context: DecodeContext<'_>) -> Option<Demanded> {
    if let Some(register) = tested(instruction, context) {
        return Some(smallvec::smallvec![(usize::from(register), Demand::Truthiness)]);
    }
    let (reads, truncates) = reads(instruction);
    let demand = if truncates { Demand::Low32 } else { Demand::Whole };
    reads.map(|reads| reads.into_iter().map(|register| (usize::from(register), demand)).collect())
}

/// The register a coercive truth test (a branch or `!`) reads for its truthiness alone. A nullish-or-false test also
/// observes nullishness, so it is an ordinary whole read.
fn tested(instruction: WideInstruction, context: DecodeContext<'_>) -> Option<Register> {
    match Operation::<(), ()>::decode(instruction, context)? {
        Operation::JumpIf { register, truth: TruthRule::Coercive, .. } => Some(register),
        Operation::LogicalNot { source, truth: TruthRule::Coercive, .. } => Some(source),
        _ => None,
    }
}

/// The demand on every register after each instruction of `code`, the least solution of the backward equations: a
/// register's demand after an instruction is the join of what its successors read of it before them. Every demand is
/// whole where `handled`, since a handler may read any register at any instruction it covers. `facts` are the forward
/// solve's int32 and exact-integer proofs, which decide where a sum passes its demand to its operands.
pub fn demands(code: &[WideInstruction], registers: usize, context: DecodeContext<'_>, handled: bool, facts: &Int32Facts) -> Demands {
    let rows = code.len() * registers;
    if handled {
        return Demands {
            registers,
            levels: vec![Demand::Whole; rows],
        };
    }
    let uses: Vec<Uses> = code
        .iter()
        .enumerate()
        .map(|(pc, &instruction)| Uses::of(pc, instruction, code.len(), context, facts))
        .collect();
    let mut levels = vec![Demand::Unread; rows];
    let mut changed = true;
    while changed {
        changed = false;
        for pc in (0..code.len()).rev() {
            changed |= settle(&uses, pc, &mut levels, registers);
        }
    }
    Demands { registers, levels }
}

/// Recomputes row `pc` of `levels` from its successors' rows; whether any demand grew.
fn settle(uses: &[Uses], pc: usize, levels: &mut [Demand], registers: usize) -> bool {
    let mut changed = false;
    for register in 0..registers {
        let demand = match uses[pc].returned == Some(register) {
            true => Demand::Whole,
            false => uses[pc].next.iter().fold(Demand::Unread, |joined, &next| {
                let after = &levels[next * registers..(next + 1) * registers];
                joined.join(before(&uses[next], after, register))
            }),
        };
        let level = &mut levels[pc * registers + register];
        if *level != demand {
            *level = demand;
            changed = true;
        }
    }
    changed
}

/// The demand on `register` before the instruction `uses` describes, given the demands `after` it, one per register: what
/// the instruction reads of it, joined with what passes through unless the instruction defines it.
fn before(uses: &Uses, after: &[Demand], register: usize) -> Demand {
    let read = match &uses.reads {
        None => Demand::Whole,
        Some(reads) => reads
            .iter()
            .filter(|(read, _)| *read == register)
            .fold(Demand::Unread, |joined, &(_, demand)| {
                joined.join(read_demand(uses, after, demand))
            }),
    };
    let passed = match uses.defined == Some(register) {
        true => Demand::Unread,
        false => after[register],
    };
    read.join(passed)
}

/// The demand a read places on its operand, given the demands `after` the instruction. An exact sum's operand observes
/// what its result does where that is Unread or Low32, and the whole value otherwise, since a truth test or a whole read
/// of the result needs the exact sum. Every other read keeps `demand`. This is monotone in `after`, as the fixpoint needs.
fn read_demand(uses: &Uses, after: &[Demand], demand: Demand) -> Demand {
    if !uses.exact_sum {
        return demand;
    }
    let result = uses
        .defined
        .and_then(|defined| after.get(defined))
        .copied()
        .unwrap_or(Demand::Whole);
    match result {
        Demand::Unread | Demand::Low32 => result,
        Demand::Truthiness | Demand::Whole => demand,
    }
}
