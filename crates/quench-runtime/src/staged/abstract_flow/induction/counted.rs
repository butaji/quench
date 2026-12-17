//! In a unit-stride counted loop with at most one additive write per iteration,
//! the previous sum lies in seed + completed_iterations * increment_range.
//! The increment can be a call result. Its interval must cover every visit.
use super::{AbstractFrame, Blocks, ControlEdge, DecodeContext, IntRange, NumberOperation, Operation, Register, Update, WideInstruction, decoded};
use crate::bytecode::Operand;
use crate::staged::abstract_frame::Slot;
use crate::staged::counted_loop::{CountedLoop, LoopPhase};
use crate::vm::operations::CheckedInt32Stage;

// The compared latch ends with the additive update, increment and jump.
const COUNTED_ROWS: usize = 2; // prep and visible counter, or update and step
const LATCH_ROWS: usize = 3;
const BACK_JUMP: usize = LATCH_ROWS - 1;

#[derive(Clone)]
pub(super) struct Sum {
    head: usize,
    pc: usize,
    counter: Update,
    /// A counted loop supplies a stride register. An increment row proves its own unit stride.
    stride: Option<Register>,
    total: Register,
    delta: Operand,
    factor: IntRange,
    seed: Option<IntRange>,
}

impl Sum {
    #[cold]
    pub(super) fn discover(
        blocks: &Blocks, code: &[WideInstruction], context: DecodeContext<'_>, latch: usize,
    ) -> Option<Self> {
        let body = blocks.ranges[latch].clone();
        let step = CountedLoop::decode(code[body.end - 1])?;
        let LoopPhase::Step { register } = step.phase else { return None };
        let start = step.target as usize;
        let head = *blocks.targets[latch].iter().find(|&&to| blocks.ranges[to].start == start)?;
        if head < COUNTED_ROWS || start + COUNTED_ROWS > body.end { return None }
        let prep = CountedLoop::decode(code[start.checked_sub(COUNTED_ROWS)?])?;
        if prep.phase != LoopPhase::Prep || prep.window != step.window || prep.target as usize != body.end {
            return None;
        }
        let pc = body.end - COUNTED_ROWS;
        let counter = step.window.counter();
        let mut sum = Self::add(code, context, head, pc, counter)?;
        if sum.total == register || step.window.registers().contains(&sum.total) { return None }
        sum.stride = Some(step.window.step());
        if !sum.isolated(blocks, code, step) { return None }
        sum.checked(blocks, code, latch)
    }

    fn add(
        code: &[WideInstruction], context: DecodeContext<'_>, head: usize, pc: usize, register: Register,
    ) -> Option<Self> {
        let Operation::Number(NumberOperation::Arithmetic(add)) =
            decoded((code[pc], &code[pc + 1..]), context, false, None)? else { return None };
        let total = add.left.register_index()?;
        let delta = add.right;
        if !add.operation.is_additive() || add.destination != total || total == register || Some(total) == delta.register_index() {
            return None;
        }
        let sign = add.operation.apply(&mut CheckedInt32Stage, 0, 1)?;
        let counter = Update { register, step: 1, start: None };
        Some(Self { head, pc, counter, stride: None, total, delta, factor: IntRange::singleton(sign), seed: None })
    }

    /// A straight-line latch ending in an in-place increment and a jump.
    /// The test can span a forward diamond. Every visit to the add must
    /// cross the increment exactly once before it can reach the add again.
    pub(super) fn compared(
        blocks: &Blocks, code: &[WideInstruction], context: DecodeContext<'_>, latch: usize,
    ) -> Option<Self> {
        let body = blocks.ranges[latch].clone();
        let &[head] = blocks.targets[latch].as_slice() else { return None };
        if head == 0 || head >= latch || body.len() < BACK_JUMP || body.end < blocks.ranges[head].start + LATCH_ROWS || blocks.targets[head - 1] != [head] {
            return None;
        }
        let pc = body.end - LATCH_ROWS;
        let row = |i: usize| decoded((code[i], &code[i + 1..]), context, false, None);
        let Operation::Jump = row(pc + BACK_JUMP)? else { return None };
        let Operation::Number(NumberOperation::IncDec(step)) = row(pc + 1)? else { return None };
        if step.decrement || step.source != step.destination { return None }
        let sum = Self::add(code, context, head, pc, step.source)?;
        sum.checked(blocks, code, latch)
    }

    /// Single entry and forward internal edges bound each visit to one
    /// update. A branch can skip an update preceding the latch. Include
    /// zero in the per-iteration contribution even for negative steps.
    fn checked(mut self, blocks: &Blocks, code: &[WideInstruction], latch: usize) -> Option<Self> {
        if !self.single_entry(blocks, code, latch) { return None }
        if self.pc < blocks.ranges[latch].start {
            self.factor = self.factor.join(IntRange::singleton(0));
        }
        Some(self)
    }

    #[cold]
    fn single_entry(&self, blocks: &Blocks, code: &[WideInstruction], latch: usize) -> bool {
        for (from, targets) in blocks.targets.iter().enumerate() {
            for &to in targets {
                if !(self.head..=latch).contains(&to) { continue }
                if to == self.head {
                    if from != latch && from != self.head - 1 { return false }
                } else if from < self.head || from >= to {
                    return false;
                }
            }
        }
        self.unchanged(blocks, code, latch)
    }

    #[cold]
    fn unchanged(&self, blocks: &Blocks, code: &[WideInstruction], latch: usize) -> bool {
        let start = blocks.ranges[self.head].start;
        let normal = blocks.kinds[self.head - 1..=latch].iter().flatten().all(|&k| k == ControlEdge::Normal);
        normal && code[start..self.pc].iter().flat_map(|row| row.written_registers())
            .all(|r| r != self.counter.register && r != self.total)
    }

    #[cold]
    fn isolated(&self, blocks: &Blocks, code: &[WideInstruction], step: CountedLoop) -> bool {
        let entry = self.head - 1;
        let start = blocks.ranges[self.head].start;
        if blocks.ranges[entry].len() != 1 || blocks.targets[entry] != [self.head] {
            return false;
        }
        for (from, targets) in blocks.targets.iter().enumerate() {
            if targets.contains(&entry) && from != entry - 1 {
                return false;
            }
        }
        // The visible-counter copy must not replace the seed. The shared
        // entry proof checks every subsequent write up to the addition.
        !code[start - 1].written_registers().any(|r| r == self.total)
            && code[start - 1..=self.pc].iter().flat_map(|ins| ins.written_registers())
                .all(|r| !step.window.registers().contains(&r))
    }

    fn observe(&mut self, frame: &AbstractFrame) -> Option<()> {
        if let Some(stride) = self.stride && frame.slot(stride).ty.int_range()? != IntRange::singleton(1) { return None }
        let seed = frame.slot(self.total).ty.int_range().filter(IntRange::fits_int32)?;
        self.seed = Some(self.seed.map_or(seed, |old| old.join(seed)));
        self.counter.observe(frame)?;
        Some(())
    }

    fn bound(&self, frame: &AbstractFrame) -> Option<IntRange> {
        let iterations = self.counter.iterations(frame.slot(self.counter.register).integer_range()?)?;
        let delta = frame.operand_slot(self.delta)?;
        let range = if self.stride.is_some() { delta.ty.int_range()? } else { delta.integer_range()? };
        let changes = range.multiply(self.factor)?;
        Self::prior(self.seed?, iterations, changes)
    }

    fn prior(seed: IntRange, iterations: IntRange, changes: IntRange) -> Option<IntRange> {
        let prior = seed.checked_add(iterations.multiply(changes)?)?;
        (prior.fits_int32() && prior.checked_add(changes)?.fits_int32()).then_some(prior)
    }
}

impl super::Induction {
    pub(super) fn enter_counted(&mut self, from: usize, sent: &[AbstractFrame]) {
        let Ok(i) = self.sums.binary_search_by_key(&(from + 1), |s| s.head) else { return };
        let [frame] = sent else { return };
        let sum = &mut self.sums[i];
        let before = (sum.seed, sum.counter.start);
        if sum.observe(frame).is_none() {
            self.sums.remove(i);
            self.changed = Some(from + 1);
        } else if before != (sum.seed, sum.counter.start) {
            self.changed = Some(from + 1);
        }
    }

    pub(in crate::staged::abstract_flow) fn refine_sum(&self, pc: usize, frame: &mut AbstractFrame) {
        if let Ok(i) = self.sums.binary_search_by_key(&pc, |s| s.pc) {
            let sum = &self.sums[i];
            if let Some(range) = sum.bound(frame) {
                let slot = frame.slot(sum.total);
                if sum.stride.is_none() && slot.ty == super::Type::NUMBER {
                    frame.slots[sum.total.index()] = Slot::of_reals(super::Reals::of_ints(range));
                } else if slot.ty == super::Type::NUMBER || slot.ty.is_int32() {
                    frame.slots[sum.total.index()] = Slot::of_ints(range);
                }
            }
        }
    }
}

use super::super::{Abstract, Body, Bypass, Snapshot};
use crate::staged::abstract_bindings::Stored;

#[derive(Clone, Copy)]
struct Visits<'a> {
    bypass: Option<Bypass>,
    proofs: Option<&'a crate::staged::abstract_program::Proofs>,
    program: Option<&'a crate::ResidualProgram>,
    code: &'a [WideInstruction],
    context: DecodeContext<'a>,
    blocks: &'a Blocks,
    before: &'a [Option<Snapshot>],
}

/// Evidence shared by flow refinement and retirement of private effects.
pub(in crate::staged) struct Covered {
    pub(in crate::staged) origin: Stored,
    pub(in crate::staged) receiver: Register,
    pub(in crate::staged) make: usize,
    pub(in crate::staged) call: usize,
    pub(in crate::staged) test: usize,
    pub(in crate::staged) exit: usize,
    pub(in crate::staged) load: usize,
    pub(in crate::staged) id: u32,
    limit: (Register, i64),
}

use crate::staged::abstract_program::{CopyEffect, Forward, Store};

impl Body<'_> {
    /// A private store at the only exit can consume the swept buffer
    /// directly, even when no later read asks for its payload.
    pub(in crate::staged) fn published_sweep(&self, context: DecodeContext<'_>,
        before: &[Option<Snapshot>], exit: usize, buffer: Register) -> Option<(std::ops::Range<usize>, usize)> {
        let visits = Visits { bypass: None, proofs: None, program: None, code: &self.code, context, blocks: &self.blocks, before };
        let pass = visits.sweep(exit, buffer)?;
        let start = self.blocks.ranges[self.blocks.block_of[pass.entry]].start;
        Some((start..pass.entry, pass.write))
    }

    pub(in crate::staged) fn filled_element(&self, stage: &Abstract, program: &crate::ResidualProgram, context: DecodeContext<'_>,
        proofs: &crate::staged::abstract_program::Proofs, before: &[Option<Snapshot>], pc: usize) -> Option<Forward> {
        Visits { bypass: None, proofs: Some(proofs), program: Some(program), code: &self.code, context, blocks: &self.blocks, before }.fill(stage, pc)
    }

    pub(in crate::staged) fn covered_visit(&self, stage: &Abstract, context: DecodeContext<'_>,
        before: &[Option<Snapshot>], pc: usize) -> Option<Covered> {
        Visits { bypass: None, proofs: None, program: None, code: &self.code, context, blocks: &self.blocks, before }.covered(stage, pc, false)
    }
}

/// A closed interval of visits. The register witness relates two
/// dynamic limits only while its value survives both loops.
struct Sweep {
    entry: usize,
    head: usize,
    body: usize,
    write: usize,
    counter: Register,
    first: IntRange,
    last: IntRange,
    limit: Option<(Register, bool)>,
    field: Option<usize>,
}

impl Visits<'_> {
    /// Extend a straight-line witness through a proven forward jump.
    /// Leave ordinary block walks unchanged when the predecessor is live.
    fn prefix(&self, start: usize) -> (Self, usize) {
        let Some(edge) = Bypass::ending(self.blocks, self.code, self.before, start) else {
            return (*self, start)
        };
        (Self { bypass: Some(edge), ..*self }, self.blocks.ranges[self.blocks.block_of[edge.guard]].start)
    }

    fn active(&self, pc: usize) -> bool { !self.bypass.is_some_and(|edge| edge.skips(pc)) }

    /// A lookup used solely by the decided guard may borrow the scalar
    /// temporary. The next row must overwrite it before any further use.
    fn guarded_child(&self, stage: &Abstract, store: Store, at: usize) -> Option<CopyEffect> {
        let edge = self.bypass?;
        if at + 1 != edge.guard || self.blocks.leaders.contains(edge.guard) { return None }
        if self.blocks.leaders.contains(at) || edge.literal(self.code, self.before, stage)? + 1 != at {
            return None
        }
        store.matches(stage, self.code[at], self.before[at].as_ref()?)?;
        Some(CopyEffect::Child { pc: at, consumer: edge.guard, store })
    }

    /// A syntactic join after an untaken jump can still belong to the
    /// same straight-line path. Stop at any loop or competing predecessor.
    fn path_start(&self, pc: usize) -> usize {
        let mut start = self.blocks.ranges[self.blocks.block_of[pc]].start;
        while start > 0 && crate::staged::abstract_flow::linear(self.blocks, self.code, self.before, start) {
            start = self.blocks.ranges[self.blocks.block_of[start - 1]].start;
        }
        start
    }

    #[cold]
    fn fill(&self, stage: &Abstract, pc: usize) -> Option<Forward> {
        use crate::bytecode::Op;
        let read = self.code[pc];
        if !matches!(read.op(), Op::GetIndex | Op::GetField) { return None }
        let receiver = read.register_b();
        let exit = self.blocks.ranges[self.blocks.block_of[pc]].start;
        if read.op() == Op::GetIndex && (exit == pc || exit + 1 == pc) && self.code.get(pc + 1)?.op() == Op::SetIndex {
            let dst = self.code[pc + 1].register_b();
            for end in [pc + 3, pc + 4] {
                if end < self.code.len() && let Some(mut pass) = self.sweep(end, dst)
                    && pass.head == pc && pass.write == pc + 1 {
                    return self.source(stage, &mut pass)
                }
            }
        }
        let exit = self.path_start(pc);
        // Walk the observed identity back through assignments. A
        // replacement may move into the old buffer's register at exit.
        let mut origin = receiver;
        let mut reads = Vec::new();
        let mut child = None;
        let publication = (exit..pc).find(|&at| self.code[at].op() == Op::SetField);
        let mut end = pc;
        // A private publication can replace a register assignment. Its
        // address and payload must both survive to the last lookup.
        if let Some(publish) = publication {
            let set = self.code[publish];
            let store = Store::child(stage, publish, set, self.before[publish].as_ref()?)?;
            let payload = set.register_a();
            let parent = set.register_b();
            if parent == payload || !self.stable(parent, publish + 1..pc)
                || (read.op() != Op::GetField && !self.stable(payload, publish + 1..pc)) { return None }
            if receiver != payload {
                // Key evaluation can separate the projection from its
                // consumer. No intervening row may use the temporary,
                // overwrite it or change the published object.
                let program = self.program?;
                while end > publish + 1 {
                    end -= 1;
                    let ins = self.code[end];
                    let row = self.before[end].as_ref()?;
                    if ins.op() == Op::GetField && ins.register_a() == receiver {
                        store.matches(stage, ins, row)?;
                        reads.push(CopyEffect::Child { pc: end, consumer: pc, store });
                        child = Some(store);
                        origin = payload;
                        break
                    }
                    use crate::compile::liveness::{register_dead, transfer};
                    self.preserves_value(stage, receiver, end)?;
                    let (inputs, _) = transfer(ins, program, &program.field_sites, &program.superinstructions);
                    if !register_dead(inputs, receiver.index()) { return None }
                }
                child?;
            }
            reads.push(CopyEffect::Owner(store));
        }
        for at in (exit..end).rev() {
            if Some(at) == publication || Self::projects(&reads, at) { continue }
            let ins = self.code[at];
            if ins.op() == Op::Move && ins.register_a() == origin {
                if publication.is_some_and(|publish| at > publish) { return None }
                origin = ins.register_b();
            } else if read.op() == Op::GetField && ins.op() == Op::SetField {
                let start = publication? + 1;
                let sibling = child?.sibling(stage, at, ins, self.before[at].as_ref()?)?;
                self.scalar_inputs(stage, start, at, ins.register_a(), &mut reads)?;
                reads.push(CopyEffect::Sibling(sibling));
            } else if read.op() == Op::GetField && ins.op() == Op::SetIndex {
                // Compare reaching definitions, not register numbers. A
                // projection of the published field can also name the
                // same object, provided only this write uses the lookup.
                let target = ins.register_b();
                let definition = self.origin(target, exit..at);
                // The published value is the definition at the store.
                // Reloading it into its own register starts a new live range.
                let bound = publication.map_or(at, |publish| publish.min(at));
                let projection = if definition != self.origin(origin, exit..bound) {
                    let store = child?;
                    let (reg, Some(load)) = definition else { return None };
                    if reg != target || load <= publication?
                        || store.matches(stage, self.code[load], self.before[load].as_ref()?)? != target {
                        return None
                    }
                    self.only_use(load, at, target)?;
                    reads.push(CopyEffect::Child { pc: load, consumer: at, store });
                    Some(store)
                } else { None };
                let (site, _) = Store::integer_write(stage, ins, self.before[at].as_ref()?, projection)?;
                // The same proof applies to the key and the stored value.
                for reg in [ins.register_c(), ins.register_a()] {
                    let (source, Some(load)) = self.origin(reg, exit..at) else { continue };
                    if source != reg || self.code[load].op() != Op::GetField || Self::projects(&reads, load) { continue }
                    self.only_use(load, at, reg)?;
                    reads.push(CopyEffect::operand(stage, load, at, self.code[load], self.before[load].as_ref()?)?);
                }
                reads.push(CopyEffect::Write { pc: at, site });
            } else {
                self.preserves_value(stage, origin, at)?;
            }
        }
        let mut pass = self.sweep(exit, origin)?;
        if pass.head != pass.write {
            use crate::staged::abstract_frame::Effect;
            if !matches!(self.before[pass.head].as_ref()?.effect, Some(Effect::Alias(r)) if r == pass.counter) {
                self.source(stage, &mut pass)?;
            }
        }
        // A disjoint named field survives every indexed write. Reuse
        // the literal's register to carry its value past the loop even
        // when the initializer temporary has been reused by the counter.
        if read.op() == Op::GetField {
            // A matched reload is retired with its only consumer.
            // Every surviving definition still kills the carried scalar.
            if pass.head == pass.write || (exit..pc).any(|at|
                self.code[at].written_registers().any(|r| r == origin) && !Self::projects(&reads, at))
            { return None }
            let block = self.blocks.ranges[self.blocks.block_of[pass.entry]].start..pass.entry;
            return Forward::field(stage, read, self.before, pc, pass.write, origin, block, child, reads, self.code, self.context, self.proofs)
        }
        // A read at the unchanged inclusive limit is covered even when
        // its value exceeds the lower bound shared by all executions.
        let key = read.operand_c().register_index()?;
        let upper = if pass.limit == Some((key, false)) && self.stable(key, pass.entry..pc) {
            pass.last.max
        } else { pass.last.min };
        Forward::filled(stage, read, self.before[pc].as_ref()?, pass.write, self.before[pass.write].as_ref()?,
            pass.first.max..=upper, child, reads)
    }

    /// Collect only pure definitions consumed exclusively by a pending
    /// store. Stop at existing inputs and keep all live computations.
    fn scalar_inputs(&self, stage: &Abstract, start: usize, at: usize, reg: Register,
        reads: &mut Vec<CopyEffect>) -> Option<()> {
        use crate::bytecode::Op;
        let mut pending = vec![(at, reg)];
        while let Some((consumer, reg)) = pending.pop() {
            let (src, Some(pc)) = self.origin(reg, start..consumer) else { continue };
            if src != reg || Self::projects(reads, pc) { continue }
            let ins = self.code[pc];
            if ins.returns_from_frame() || ins.defined_register()? != reg { return None }
            let row = self.before[pc].as_ref()?;
            self.only_use(pc, consumer, reg)?;
            match ins.op() {
                Op::GetField => {
                    reads.push(CopyEffect::operand(stage, pc, consumer, ins, row)?);
                    continue
                }
                Op::LoadConst if row.effect.is_none() => {}
                Op::Binary => {
                    let op = crate::staged::abstract_flow::IntegerArithmetic::read(ins, row, self.context)?;
                    pending.extend(op.checked_inputs()?.into_iter().flatten().map(|input| (pc, input)));
                }
                _ => return None,
            }
            reads.push(CopyEffect::Operand { pc, consumer, lookup: None });
        }
        Some(())
    }

    /// The reaching definition must have no intervening use. The
    /// retirement pass checks liveness after the consumer as well.
    fn only_use(&self, load: usize, consumer: usize, reg: Register) -> Option<()> {
        use crate::compile::liveness::{register_dead, transfer};
        let program = self.program?;
        for &op in &self.code[load + 1..consumer] {
            let (inputs, _) = transfer(op, program, &program.field_sites, &program.superinstructions);
            if !register_dead(inputs, reg.index()) { return None }
        }
        Some(())
    }

    fn projects(reads: &[CopyEffect], at: usize) -> bool {
        reads.iter().any(|r| matches!(r,
            CopyEffect::Child { pc, .. } | CopyEffect::Operand { pc, .. } if *pc == at))
    }

    fn stable(&self, reg: Register, span: std::ops::Range<usize>) -> bool {
        !span.filter(|&pc| self.active(pc)).flat_map(|pc| self.code[pc].written_registers()).any(|r| r == reg)
    }

    /// Key and value expressions can compute with integers without
    /// observing a private object. The destination must not replace it.
    fn preserves_value(&self, stage: &Abstract, receiver: Register, at: usize) -> Option<()> {
        let ins = self.code[at];
        let row = self.before[at].as_ref()?;
        if Store::preserves(receiver, stage, ins, row) { return Some(()) }
        if ins.written_registers().any(|reg| reg == receiver) { return None }
        crate::staged::abstract_flow::IntegerArithmetic::read(ins, row, self.context)?;
        Some(())
    }

    /// Between two traversals, construction and primitive arithmetic
    /// may compute a new buffer without touching the old one. Neither
    /// may rebind the source, and arithmetic must not invoke coercion.
    fn preserves_source(&self, stage: &Abstract, receiver: Register, at: usize) -> Option<()> {
        use crate::bytecode::Op;
        let ins = self.code[at];
        let row = self.before[at].as_ref()?;
        if self.preserves_value(stage, receiver, at).is_some() { return Some(()) }
        if ins.written_registers().any(|reg| reg == receiver) { return None }
        if ins.op() == Op::MakeObjectLiteral || self.proofs.is_some_and(|p| p.preserves(ins, row)) { return Some(()) }
        if ins.op() == Op::JumpBinaryFalse && matches!(row.effect, Some(crate::staged::abstract_frame::Effect::Branch(false))) {
            return Some(())
        }
        None
    }

    /// Follow assignments along a straight-line path. Keep the defining
    /// instruction to distinguish equal ranges from identical inputs.
    fn origin(&self, mut reg: Register, span: std::ops::Range<usize>) -> (Register, Option<usize>) {
        for pc in span.rev().filter(|&pc| self.active(pc)) {
            let ins = self.code[pc];
            if ins.written_registers().any(|r| r == reg) {
                if ins.op() != crate::bytecode::Op::Move { return (reg, Some(pc)) }
                reg = ins.register_b();
            }
        }
        (reg, None)
    }

    fn binding(&self, stage: &Abstract, exit: usize, end: usize, until: usize)
        -> Option<(usize, Option<(Store, Register)>)> {
        use crate::bytecode::Op;
        let mut start = exit;
        let mut owner = None;
        // The length and element may independently use either alias.
        // Establish the binding once, before inspecting either consumer.
        if self.code[exit].op() == Op::MakeArray {
            if exit + 2 > end { return None }
            let parent = self.code[exit].register_a();
            let set = self.code[exit + 1];
            if set.register_b() != parent || set.register_a() == parent
                || !self.stable(parent, exit + 2..until) { return None }
            let store = Store::child(stage, exit + 1, set, self.before[exit + 1].as_ref()?)?;
            owner = Some((store, set.register_a()));
            start += 2;
        } else if let Some(pc) = (exit..end).find(|&pc| matches!(self.code[pc].op(),
            Op::MakeObject2 | Op::MakeObjectLiteral | Op::GetField))
            && self.code[pc].op() != Op::GetField
            && let Some((store, input)) = Store::literal_child(stage, pc, self.code[pc],
                self.before[pc].as_ref()?, self.before[pc + 1].as_ref()?) {
            let parent = self.code[pc].register_a();
            let (original, None) = self.origin(input, exit..pc) else { return None };
            if parent == original || !self.stable(parent, pc + 1..until) { return None }
            for at in exit..pc { self.preserves_source(stage, original, at)?; }
            owner = Some((store, original));
            start = pc + 1;
        }
        Some((start, owner))
    }

    fn scalar_read(&self, stage: &Abstract, exit: usize, receiver: Register, pc: usize) -> Option<CopyEffect> {
        let ins = self.code[pc];
        if pc <= exit || ins.op() != crate::bytecode::Op::GetField || ins.register_a() == receiver { return None }
        let make = if let Some(edge) = self.bypass.filter(|edge| edge.resume == pc) {
            let make = edge.literal(self.code, self.before, stage)?;
            if make < exit || self.blocks.leaders.contains(make + 1) || self.blocks.leaders.contains(edge.guard) {
                return None
            }
            make
        } else {
            if self.blocks.leaders.contains(pc) { return None }
            pc - 1
        };
        let (atom, input) = Store::scalar_from(stage, make, pc, self.code, self.before)?;
        Some(CopyEffect::Bound { pc, input, atom })
    }

    /// The last operand of a comparison may reload the fill limit.
    /// Return the beginning of that projection, so the arithmetic
    /// proof must still account for every preceding instruction.
    fn projected_limit(&self, stage: &Abstract, at: usize, other: Register) -> Option<(usize, Register, Option<Bypass>)> {
        let (path, exit) = self.prefix(self.blocks.ranges[self.blocks.block_of[at]].start);
        let (start, limit) = path.limit_origin(stage, at, other, exit)?;
        Some((start, limit, path.bypass))
    }

    fn limit_origin(&self, stage: &Abstract, at: usize, other: Register, exit: usize) -> Option<(usize, Register)> {
        use crate::bytecode::Op;
        let (first, owner) = self.binding(stage, exit, at, at + 1)?;
        let (receiver, child, start) = match self.origin(self.code[at].register_b(), exit..at) {
            (reg, None) => (reg, None, at),
            (_, Some(pc)) if pc + 1 == at && self.code[pc].op() == Op::GetField => {
                let (store, reg) = owner?;
                let dst = store.matches(stage, self.code[pc], self.before[pc].as_ref()?)?;
                if dst == reg || dst != self.code[at].register_b() { return None }
                (reg, Some(store), pc)
            }
            _ => return None,
        };
        if owner.is_some_and(|(_, reg)| reg != receiver) || !self.stable(other, start..at + 1)
            || !self.stable(receiver, exit..at + 1) { return None }
        // A stable pointer alone says nothing about writes through
        // aliases, including those before the arithmetic definition.
        for pc in first..start {
            if !self.active(pc) || owner.and_then(|(store, _)| self.guarded_child(stage, store, pc)).is_some() { continue }
            if self.scalar_read(stage, exit, receiver, pc).is_none() {
                self.preserves_source(stage, receiver, pc)?;
            }
        }
        let producer = self.sweep(exit, receiver)?;
        let limit = producer.limit?.0;
        if producer.head != producer.write || !self.stable(limit, producer.entry..at + 1) { return None }
        self.field_limit(stage, &producer, receiver, limit, at, child)?;
        Some((start, limit))
    }

    /// A copy is itself an identity fill if each load observes the
    /// corresponding counter written by its producer.
    fn source(&self, stage: &Abstract, pass: &mut Sweep) -> Option<Forward> {
        let (path, exit) = self.prefix(self.path_start(pass.entry));
        path.source_from(stage, pass, exit)
    }

    fn source_from(&self, stage: &Abstract, pass: &mut Sweep, exit: usize) -> Option<Forward> {
        let read = self.code[pass.head];
        use crate::bytecode::Op;
        let mut receiver = read.register_b();
        let (start, owner) = self.binding(stage, exit, pass.entry, pass.write + 1)?;
        let mut child = None;
        let mut reads = Vec::new();
        if pass.body != pass.head {
            let projection = self.code[pass.body];
            let parent = projection.register_b();
            if !self.stable(parent, pass.entry..pass.write + 1) { return None }
            if projection.op() == Op::Move {
                let (source, None) = self.origin(parent, exit..pass.entry) else { return None };
                receiver = source;
            } else {
                let (store, original) = owner?;
                store.matches(stage, projection, self.before[pass.body].as_ref()?)?;
                child = Some(store);
                reads.push(CopyEffect::Child { pc: pass.body, consumer: pass.head, store });
                receiver = original;
            }
        }
        if owner.is_some_and(|(_, reg)| reg != receiver) { return None }
        let producer = self.sweep(exit, receiver)?;
        if producer.head != producer.write || producer.first.max > pass.first.min { return None }
        let mut at = start;
        while at < pass.entry {
            if let Some(edge) = self.bypass.filter(|edge| edge.guard == at) {
                at = edge.resume;
                continue
            }
            if let Some(read) = owner.and_then(|(store, _)| self.guarded_child(stage, store, at)) {
                reads.push(read);
                at += 1;
                continue
            }
            let ins = self.code[at];
            if ins.op() != Op::GetField {
                self.preserves_source(stage, receiver, at)?;
                at += 1;
                continue
            }
            if let Some(read) = self.scalar_read(stage, exit, receiver, at) {
                reads.push(read);
                at += 1;
                continue
            }
            let mut binding = None;
            if let Some((store, _)) = owner
                && let Some(dst) = store.matches(stage, ins, self.before[at].as_ref()?) {
                if dst == receiver || at + 1 >= pass.entry || self.code[at + 1].op() != Op::GetField
                    || self.code[at + 1].register_b() != dst { return None }
                binding = Some(store);
                reads.push(CopyEffect::Child { pc: at, consumer: at + 1, store });
                at += 1;
            } else if self.origin(ins.register_b(), exit..at) != (receiver, None) {
                return None
            }
            reads.push(self.field_limit(stage, &producer, receiver, producer.limit?.0, at, binding)?);
            at += 1;
        }
        if let Some(pc) = pass.field {
            let (limit, _) = producer.limit?;
            if pc >= pass.entry {
                // A compared loop evaluates the lookup again on every
                // back edge. Its input must survive the entire body.
                let base = self.code[pass.entry + 1].register_b();
                if !self.stable(base, pass.entry..pass.write + 1)
                    || self.origin(base, exit..pass.entry) != (receiver, None) { return None }
                reads.push(self.field_limit(stage, &producer, receiver, limit, pc, None)?);
            } else if !matches!(reads.last(), Some(CopyEffect::Bound { pc: at, .. }) if *at == pc) {
                return None
            }
            pass.limit = Some((limit, pass.limit.is_some_and(|(_, strict)| strict)));
        }
        if reads.iter().any(|read| matches!(read, CopyEffect::Bound { .. }))
            && !self.stable(producer.limit?.0, producer.entry..pass.head) { return None }
        if pass.last.max > producer.last.min {
            let (limit, strict) = producer.limit?;
            let (other, exclusive) = pass.limit?;
            if limit != other || (strict && !exclusive)
                || !self.stable(limit, producer.entry..pass.head)
            { return None }
        }
        // Only retire the owner store after all dependent reads.
        if let Some((store, _)) = owner && self.code[exit].op() == Op::MakeArray { reads.push(CopyEffect::Owner(store)); }
        Forward::identity(stage, read, self.before[pass.head].as_ref()?, producer.write,
            self.before[producer.write].as_ref()?, pass.counter, self.before[pass.write].as_ref()?, child, reads)
    }

    /// Recover the register that initialized a private length. Compare
    /// definitions, never just the ranges of two independent inputs.
    fn field_limit(&self, stage: &Abstract, producer: &Sweep, receiver: Register,
        limit: Register, at: usize, child: Option<Store>) -> Option<CopyEffect> {
        use crate::bytecode::{FieldLookup, Op};
        use crate::staged::abstract_frame::{Access, Effect};
        let read = self.code[at];
        let FieldLookup::Atom { base, atom, .. } = read.field_lookup()? else { return None };
        if base.register_index()? != read.register_b() || read.register_a() == receiver
            || self.program?.atoms.get(atom.index())?.parse::<i32>().is_ok() { return None }
        let Effect::Field { base, atom: key, access: Access::Read(..) } = self.before[at].as_ref()?.effect? else { return None };
        let site = Store::reached_site(stage, base, child)?;
        if key != atom { return None }
        stage.plain_indexed_literal(site)?;
        let start = self.blocks.ranges[self.blocks.block_of[producer.entry]].start;
        let mut pc = producer.entry;
        while pc > start && matches!(self.code[pc - 1].op(), Op::LoadConst | Op::Move) {
            pc -= 1;
        }
        if pc == start || !self.stable(receiver, pc..producer.entry) { return None }
        let init = self.code[pc - 1];
        match init.op() {
            Op::SetField if stage.typed_table(site) && init.register_b() == receiver
                && init.atom_index() == atom && init.register_a() == limit
                && self.stable(limit, pc..producer.entry) => Some(()),
            Op::MakeObjectLiteral if init.register_a() == receiver => {
                let mut inputs = stage.literal_inputs(site)?;
                let (name, input) = inputs.next()?;
                if name != atom || inputs.next().is_some() { return None }
                (self.origin(input, start..pc - 1) == self.origin(limit, start..producer.entry)).then_some(())
            }
            _ => None,
        }?;
        Some(CopyEffect::Bound { pc: at, input: limit, atom })
    }

    fn sweep(&self, exit: usize, receiver: Register) -> Option<Sweep> {
        use crate::bytecode::Op;
        use crate::staged::meaning_facts::loaded_constant_index;
        let block = self.blocks.block_of[exit];
        if self.blocks.ranges[block].start != exit { return None }
        let latch = exit.checked_sub(1)?;
        let counted = CountedLoop::decode(self.code[latch]);
        let write = latch.checked_sub(if counted.is_some() { 1 } else { 2 })?;
        let store = self.code[write];
        if store.op() != Op::SetIndex || store.register_b() != receiver { return None }
        let head = write.checked_sub(usize::from(store.register_a() != store.register_c()))?;
        let load = self.code[head];
        let body = if head != write && head > 0
            && matches!(self.code[head - 1].op(), Op::Move | Op::GetField)
            && self.code[head - 1].register_a() == load.register_b()
        { head - 1 } else { head };
        let mut field = None;
        let (entry, test, counter, first, last, mut limit) = if let Some(step) = counted {
            let LoopPhase::Step { register } = step.phase else { return None };
            let entry = body.checked_sub(COUNTED_ROWS)?;
            let prep = CountedLoop::decode(self.code[entry])?;
            let copy = self.code[body - 1];
            let window = step.window;
            if prep.phase != LoopPhase::Prep || prep.window != window || prep.target as usize != exit
                || step.target as usize != body || window.registers().contains(&receiver)
                || window.registers().contains(&register) || copy.op() != Op::Move
                || copy.register_a() != register || copy.register_b() != window.counter()
            { return None }
            let slots = &self.before[entry].as_ref()?.slots;
            let range = |r: Register| slots[r.index()].ty.int_range().filter(IntRange::fits_int32);
            if range(window.step())? != IntRange::singleton(1) { return None }
            if head != write && [load.register_a(), load.register_b()].iter().any(|r| window.registers().contains(r)) {
                return None
            }
            let limit = entry.checked_sub(2).and_then(|at| {
                let ins = self.code[at];
                if head != write && ins.op() == Op::GetField && ins.register_a() == window.limit()
                    && !self.code[at + 1].written_registers().any(|r| r == window.limit()) {
                    field = Some(at);
                }
                (ins.op() == Op::Move && ins.register_a() == window.limit()
                    && !self.code[at + 1].written_registers().any(|r| r == window.limit() || r == ins.register_b()))
                    .then(|| (ins.register_b(), false))
            });
            (entry, entry, register, range(window.counter())?, range(window.limit())?, limit)
        } else {
            let test = body.checked_sub(1)?;
            if self.code[latch].op() != Op::Jump { return None }
            let header = self.code[latch].jump_target() as usize;
            if header != test {
                let at = test.checked_sub(1)?;
                if head == write || self.code[at].op() != Op::GetField { return None }
                if header != at {
                    if header.checked_add(1)? != at { return None }
                    let projection = self.code[header];
                    if projection.op() != Op::Move || projection.register_a() != self.code[at].register_b()
                        || [receiver, load.register_b()].contains(&projection.register_a()) { return None }
                }
                field = Some(at);
            }
            let entry = header.checked_sub(1)?;
            let guard = self.code[test];
            if guard.op() != Op::JumpBinaryFalse || guard.jump_target() as usize != exit
            { return None }
            let (counter, limit, strict) = crate::staged::induction::bound_operand(guard)?;
            if let Some(at) = field {
                if header != at && self.code[header].register_a() == counter { return None }
                let dst = self.code[at].register_a();
                if limit.register_index()? != dst || [receiver, counter, load.register_b()].contains(&dst) { return None }
            }
            let init = self.code[entry];
            let update = super::update(&self.code[write + 1..exit], self.context, &|_| None)?;
            if Some(counter) == limit.register_index() || init.defined_register()? != counter
                || update.register != counter || update.step != 1 { return None }
            let seed = self.context.constant(loaded_constant_index(init)?)?.immediate()?.as_int()?;
            let bound = if let Some(reg) = limit.register_index() {
                self.before[if field.is_some() { test } else { entry }].as_ref()?.slots[reg.index()].ty.int_range().filter(IntRange::fits_int32)?
            } else {
                let index = usize::from(limit.constant_index()?);
                IntRange::singleton(self.context.constant(index)?.immediate()?.as_int()?)
            };
            if head != write && Some(load.register_a()) == limit.register_index() { return None }
            (entry, test, counter, IntRange::singleton(seed), bound.subtract(IntRange::singleton(i32::from(strict)))?,
                limit.register_index().map(|r| (r, strict)))
        };
        if head != write && (load.op() != Op::GetIndex || load.operand_c().register_index()? != counter
            || load.register_a() != store.register_a() || load.register_b() == counter
            || [receiver, counter, load.register_b()].contains(&load.register_a()))
        { return None }
        if body != head && (load.register_b() == receiver
            || limit.is_some_and(|(reg, _)| reg == load.register_b())) { return None }
        if receiver == counter || store.register_c() != counter || first.max > last.min
            || last.max >= i64::from(i32::MAX) { return None }
        if let Some(at) = field && let Some(crate::staged::abstract_frame::Effect::Alias(reg)) = self.before[at].as_ref()?.effect {
            limit = Some((reg, limit.is_some_and(|(_, strict)| strict)));
        }
        self.single_entry(entry, if test == entry { body } else { entry + 1 }, exit)?;
        for (from, targets) in self.blocks.targets.iter().enumerate() {
            for (&to, &kind) in targets.iter().zip(&self.blocks.kinds[from]) {
                if to == block && (kind != ControlEdge::Normal
                    || ![test, latch].contains(&(self.blocks.ranges[from].end - 1))) { return None }
            }
        }
        Some(Sweep { entry, head, body, write, counter, first, last, limit, field })
    }

    /// A counted visit is shared by an inline update and a direct method
    /// call. The producer must dominate every visit to this receiver.
    #[cold]
    fn counted_visits(&self, pc: usize, receiver: Register, argument: Option<Register>) -> Option<(usize, IntRange, Option<i32>)> {
        use crate::bytecode::Op;
        let prep_pc = pc.checked_sub(COUNTED_ROWS)?;
        let prep = CountedLoop::decode(self.code[prep_pc])?;
        let end = prep.target as usize;
        if prep.phase != LoopPhase::Prep || end != pc + 4 + usize::from(argument.is_some()) { return None }
        let step = CountedLoop::decode(*self.code.get(end - 1)?)?;
        let LoopPhase::Step { register } = step.phase else { return None };
        if step.window != prep.window || step.target as usize != pc
            || register == receiver || step.window.registers().contains(&receiver)
            || step.window.registers().contains(&register)
            || self.code[pc..end - 1].iter().flat_map(|op| op.written_registers())
                .any(|r| r == receiver || step.window.registers().contains(&r))
        { return None }
        // Require a single path from the producer through preparation.
        // The only other entrance to the read is the counted backedge.
        let mut call = prep_pc.checked_sub(1)?;
        while matches!(self.code[call].op(), Op::Move | Op::LoadConst) {
            call = call.checked_sub(1)?;
        }
        if self.code[call].op() != Op::Call || self.code[pc - 1].op() != Op::Move
            || self.code[pc - 1].register_a() != register
            || self.code[call + 1..pc].iter().flat_map(|ins| ins.written_registers()).any(|r| r == receiver)
        { return None }
        self.single_entry(call, pc, end)?;
        let inputs = &self.before.get(prep_pc)?.as_ref()?.slots;
        let range = |r: Register| inputs[r.index()].ty.int_range().filter(IntRange::fits_int32);
        if range(prep.window.step())? != IntRange::singleton(1) { return None }
        let counter = Update { register: prep.window.counter(), start: Some(range(prep.window.counter())?), step: 1 };
        let visits = counter.iterations(range(prep.window.limit())?)?.join(IntRange::singleton(0));
        let initial = if let Some(arg) = argument {
            let start = counter.start?;
            if arg != register || start.min != start.max || self.code[pc - 1].register_b() != step.window.counter()
                || self.code[pc..pc + 2].iter().flat_map(|op| op.written_registers()).any(|r| r == arg)
            { return None }
            Some(i32::try_from(start.min).ok()?)
        } else { None };
        Some((call, visits, initial))
    }

    fn single_entry(&self, call: usize, header: usize, end: usize) -> Option<()> {
        let first = self.blocks.block_of[call];
        let head = self.blocks.block_of[header];
        let last = self.blocks.block_of[end - 1];
        for (from, targets) in self.blocks.targets.iter().enumerate() {
            for (&to, &kind) in targets.iter().zip(&self.blocks.kinds[from]) {
                if first < to && to <= last && (kind != ControlEdge::Normal
                    || (from + 1 != to && !(from == last && to == head))) {
                    return None;
                }
            }
        }
        Some(())
    }

    /// Compared loops have an explicit counter initializer and a separate
    /// latch. Use the bound before entering the loop, never a partial
    /// interval observed during the fixpoint.
    #[cold]
    fn compared_visits(&self, pc: usize, receiver: Register, argument: Option<Register>) -> Option<(usize, IntRange, Option<i32>)> {
        use crate::bytecode::Op;
        use crate::staged::meaning_facts::loaded_constant_index;
        let call = pc.checked_sub(3)?;
        let header = pc - 1;
        let end = pc + 5 + usize::from(argument.is_some());
        let &[make, init, test, .., jump] = self.code.get(call..end)? else { return None };
        if make.op() != Op::Call || jump.op() != Op::Jump || jump.jump_target() as usize != header
            || test.op() != Op::JumpBinaryFalse || test.jump_target() as usize != end
        { return None }
        let (counter, limit, strict) = crate::staged::induction::bounds(test)?;
        if init.defined_register()? != counter || [receiver, limit].contains(&counter)
            || self.code[pc..end - 2].iter().flat_map(|row| row.written_registers())
                .any(|r| [receiver, counter, limit].contains(&r))
        { return None }
        let start = self.context.constant(loaded_constant_index(init)?)?.immediate()?.as_int()?;
        let mut update = super::update(&self.code[end - 2..end], self.context, &|_| None)?;
        if update.register != counter || update.step != 1 { return None }
        self.single_entry(call, header, end)?;
        let inputs = &self.before.get(call + 1)?.as_ref()?.slots;
        let bound = inputs[limit.index()].ty.int_range().filter(IntRange::fits_int32)?;
        let last = bound.subtract(IntRange::singleton(i32::from(strict)))?;
        update.start = Some(IntRange::singleton(start));
        update.reached(last)?;
        if argument.is_some_and(|arg| arg != counter) { return None }
        Some((call, update.iterations(last)?.join(IntRange::singleton(0)), argument.map(|_| start)))
    }

    fn counted_call(&self, stage: &Abstract, pc: usize, site: crate::staged::Invocation)
        -> Option<(crate::staged::abstract_bindings::Stored, Register, usize)> {
        use crate::bytecode::Op;
        let bind = self.code[pc.checked_sub(1)?];
        let argument = (bind.op() == Op::Move).then(|| bind.register_b());
        let head = pc.checked_sub(2 + usize::from(argument.is_some()))?;
        if self.code[head].op() != Op::Move || self.code[pc].op() != Op::Call { return None }
        let receiver = self.code[head].register_b();
        let (make, visits, counter_start) = self.counted_visits(head, receiver, argument)
            .or_else(|| self.compared_visits(head, receiver, argument))?;
        let origin = crate::staged::abstract_program::Origin::counted(
            stage, self.code, self.before, make, pc, site, visits.max.try_into().ok()?, counter_start,
        )?;
        Some((origin, receiver, make))
    }

    /// A lower bound on the original limit at the read proves that the
    /// first visit took place. Never use the widened counter at loop exit.
    #[cold]
    fn covered(&self, stage: &Abstract, pc: usize, direct: bool) -> Option<Covered> {
        use crate::bytecode::Op;
        use crate::staged::{Invocation, abstract_frame::Effect};
        let previous = pc.checked_sub(1)?;
        let load = if self.code[previous].op() == Op::LoadConst { previous.checked_sub(1)? } else { previous };
        if self.code[load].op() != Op::GetField { return None }
        let first = self.blocks.ranges[self.blocks.block_of[load]].start;
        if self.blocks.block_of[load] != self.blocks.block_of[pc] { return None }
        let previous = first.checked_sub(1)?;
        let guarded = self.code[previous].op() == Op::JumpBinaryFalse
            && self.blocks.ranges[self.blocks.block_of[previous]].start == previous;
        if !guarded && !direct { return None }
        let exit = if guarded { previous } else { first };
        let latch = exit.checked_sub(1)?;
        let (call, bound, start, test, begin) = if let Some(step) = CountedLoop::decode(self.code[latch]) {
            let head = step.target as usize;
            let prep = head.checked_sub(COUNTED_ROWS)?;
            let before = self.before.get(prep)?.as_ref()?;
            let range = before.slots[step.window.counter().index()].ty.int_range()?;
            if range.min != range.max { return None }
            let start = range.max;
            let begin = prep.checked_sub(2)?;
            let copy = *self.code.get(begin)?;
            if copy.op() != Op::Move || copy.register_a() != step.window.limit() { return None }
            (latch.checked_sub(1)?, copy.register_b(), start, prep, begin)
        } else {
            let header = self.code[latch];
            if header.op() != Op::Jump { return None }
            let test = header.jump_target() as usize;
            let (_, bound, strict) = crate::staged::induction::bounds(*self.code.get(test)?)?;
            let init = self.code[test.checked_sub(1)?];
            let index = crate::staged::meaning_facts::loaded_constant_index(init)?;
            let start = self.context.constant(index)?.immediate()?.as_int()?.checked_add(i32::from(strict))?;
            (latch.checked_sub(2)?, bound, i64::from(start), test, test)
        };
        let invocation = Invocation::of(self.code[call], self.context)?;
        let (origin, receiver, make) = self.counted_call(stage, call, invocation)?;
        let Effect::Direct(id) = self.before[call].as_ref()?.effect? else { return None };
        let inputs = &self.before[pc].as_ref()?.slots;
        if inputs[bound.index()].ty.int_range()?.min < start { return None }
        // No side entrance into the exit test or its fallthrough, and
        // neither the limit nor the receiver may have been rebound.
        let test_block = self.blocks.block_of[exit];
        let read_block = self.blocks.block_of[load];
        for (from, targets) in self.blocks.targets.iter().enumerate() {
            for (&to, &kind) in targets.iter().zip(&self.blocks.kinds[from]) {
                if guarded && to == read_block && (from != test_block || kind != ControlEdge::Normal)
                    || to == test_block && (kind != ControlEdge::Normal
                        || ![latch, test].contains(&(self.blocks.ranges[from].end - 1)))
                { return None }
            }
        }
        if self.code[begin..pc].iter().flat_map(|op| op.written_registers()).any(|r| r == bound)
            || self.code[exit..load].iter().any(|op| op.written_registers().any(|r| r == receiver)
                || !matches!(op.op(), Op::JumpBinaryFalse | Op::LoadName | Op::LoadEnvLocal | Op::GetField))
        { return None }
        if !guarded {
            for at in first..load {
                if !crate::staged::abstract_program::Store::preserves(receiver, stage,
                    self.code[at], self.before[at].as_ref()?) { return None }
            }
        }
        Some(Covered { origin, receiver, make, call, test, exit, load, id, limit: (bound, start) })
    }
}

impl super::super::Flow<'_> {
    fn visits(&self) -> Visits<'_> {
        Visits { bypass: None, proofs: self.program.as_ref().map(|(_, _, calls)| &calls.proofs),
            program: self.program.as_ref().map(|(set, _, _)| set.function(self.entry.at.0).0), code: self.code, context: self.context, blocks: self.blocks, before: &self.before }
    }

    pub(in crate::staged::abstract_flow) fn projected_limit(&self, at: usize, other: Register) -> Option<(usize, Register, Option<Bypass>)> {
        self.visits().projected_limit(&self.stage.borrow(), at, other)
    }

    pub(in crate::staged::abstract_flow) fn counted_receiver(
        &mut self, pc: usize, site: crate::staged::Invocation,
    ) -> Option<crate::staged::abstract_bindings::Stored> {
        self.visits().counted_call(&self.stage.borrow(), pc, site).map(|(origin, ..)| origin)
    }

    /// Both placements prove the very same read, additive row and write.
    #[cold]
    pub(in crate::staged::abstract_flow) fn counted_field(
        &mut self, pc: usize, frame: &AbstractFrame,
    ) -> Option<(Register, Slot)> {
        use crate::bytecode::{FieldBase, FieldLookup, Op};
        // The same receiver field can supply the key before the update.
        // Match the update once and carry its prior range to either read.
        let start = self.selected_start(pc)?;
        let offset = pc.checked_sub(start)?;
        let guarded = if (offset == 0 || matches!(self.code[pc - 1].op(), Op::Return | Op::SetField | Op::SetThisFieldStrict | Op::SetIndex)) && self.code[start..].iter().take(4).any(|i| i.op() == Op::JumpBinaryFalse) {
            let (set, _, calls) = self.program.as_ref()?;
            calls.guarded_store(self.stage.get_mut(), self.code, start, self.before[start].as_ref()?, &frame.stored, set, self.entry.at.0)
                .filter(|proof| offset == 0 || proof.update == pc)
        } else { None };
        let guard = guarded.is_some();
        let at = if let Some(proof) = guarded {
            proof.update
        } else if (offset == 1 || offset == 2) && self.code[start].op() == Op::GetField
            && self.code.get(start + 2)?.op() == Op::GetField && self.code.get(start + 3)?.op() == Op::SetIndex {
            start + 4
        } else if offset == 1 && self.code[start].op() == Op::GetField {
            let store = self.code.get(pc + 1..)?.iter().position(|i| i.op() != Op::LoadConst)? + pc + 1;
            if self.code[store].op() != Op::SetIndex { return None }
            store + 1
        } else { pc };
        let read = *self.code.get(at)?;
        if read.op() != Op::GetField { return None }
        let repeated = crate::staged::abstract_program::Readback::at(self.code, at);
        let arithmetic = at + if repeated.is_some() { 4 } else { 1 };
        let &[update, write, exit] = self.code.get(arithmetic..arithmetic + 3)? else { return None };
        let FieldLookup::Atom { atom, base, .. } = read.field_lookup()? else { return None };
        if at != pc {
            let FieldLookup::Atom { atom: key, base: owner, .. } = self.code[pc].field_lookup()? else { return None };
            if owner != base || key != atom { return None }
        }
        let receiver = match (base, write.op()) {
            (FieldBase::THIS, Op::SetThisFieldStrict) => None,
            (_, Op::SetField) if base.register_index()? == write.register_b() => Some(write.register_b()),
            _ => return None,
        };
        if write.atom_index() != atom { return None }
        let Operation::Number(NumberOperation::Arithmetic(add)) =
            decoded((update, &self.code[arithmetic + 1..]), self.context, false, None)? else { return None };
        if !add.operation.is_additive() || add.left.register_index()? != read.register_a()
            || write.register_a() != add.destination
            || receiver.is_some_and(|r| [read.register_a(), add.destination].contains(&r))
        { return None }
        let (_, _, calls) = self.program.as_ref()?;
        let returns = exit.op() == Op::Return || (exit.op() == Op::LoadConst
            && self.code.get(arithmetic + 3)?.op() == Op::Return);
        let (seed, visits) = if (guard || at == start || matches!(self.code[at - 1].op(), Op::SetIndex | Op::SetField | Op::SetThisFieldStrict)) && receiver.is_none_or(|r| r.index() == 0) && returns {
            let (seed, prior) = calls.counted_seed(
                self.stage.get_mut(), self.context, &self.code[start..if guard { start } else { at }], &self.before[start..=pc], &frame.stored,
            )?;
            (seed, IntRange { min: 0, max: i64::from(prior) })
        } else {
            if at != pc { return None }
            let (call, visits, _) = self.visits().counted_visits(pc, receiver?, None)?;
            let (_, seed) = calls.initial_read(
                self.stage.get_mut(), self.entry.at.0, call, [self.code[call], read],
                [&self.before[call], &self.before[pc]],
            )?;
            (seed, visits)
        };
        let sign = add.operation.apply(&mut CheckedInt32Stage, 0, 1)?;
        let delta = match repeated {
            Some(path) if at == 4 && add.right.register_index()? == path.destination => {
                let index = crate::staged::meaning_facts::loaded_constant_index(path.value)?;
                IntRange::singleton(self.context.constant(index)?.immediate()?.as_int()?)
            }
            None if add.right.constant_index().is_some() => frame.operand_slot(add.right)?.ty.int_range()?,
            _ => return None,
        };
        let changes = delta.multiply(IntRange::singleton(sign))?;
        let prior = Sum::prior(seed.ty.int_range()?, visits, changes)?;
        Some((self.code[pc].register_a(), Slot::of_ints(prior)))
    }
}

impl super::super::Flow<'_> {
    #[cold]
    pub(in crate::staged::abstract_flow) fn counted_element(&mut self, pc: usize) -> Option<(Slot, crate::staged::abstract_frame::Effect)> {
        if let Some(proof) = self.visits().fill(&self.stage.borrow(), pc) {
            if let Forward::Indexed { value, .. } = proof { return Some((value, self.before[pc].as_ref()?.effect?)) }
        }
        let Covered { id, origin, receiver, limit, load, .. } = self.visits().covered(&self.stage.borrow(), pc, true)?;
        let (_, _, calls) = self.program.as_ref()?;
        calls.covered_element(self.stage.get_mut(), id, origin, receiver, limit, &self.code[load..=pc], &self.before[load..=pc])
    }
}
