//! The abstract solve of one function within its program's (`abstract_program`): every instruction's staged row run on the abstract stage
//! (`abstract_stage`) over the abstract frame (`abstract_frame`), block by block to the fixpoint
//! (`dataflow::solve`). A branch sends only the edges its condition may take, each refined by the
//! types its row proved for that edge, so the facts the projection is given are the rows' own
//! outcomes and no transfer function is written for any opcode (Van Horn and Might, "Abstracting
//! Abstract Machines", ICFP 2010; Cousot and Cousot, POPL 1977, for the widening at joins).

use super::abstract_calls::{realize, realize_super};
use super::abstract_frame::{
    AbstractControl, AbstractFrame, Constants, Effect, Slot, Snapshot, TableEntries,
};
use super::abstract_program::{Calls, EntryPath};
use super::abstract_stage::{Abstract, AbstractValue};
use super::abstract_word::AbstractCond;
use super::exits::Exits;
use super::int32_facts::{Demand, Int32Facts};
use super::{DecodeContext, Edge, Operation};
use crate::bytecode::{
    ControlEdge, Successors, ThrownValueSlot, WideInstruction, branch_table_entries,
};
use crate::compile::aot_facts::Blocks;
use crate::bitset::BitSet;
use crate::dataflow;
use crate::staged::program_set::ProgramSet;
use rows::step;

pub(super) mod coverage;
mod induction;
mod propagation;
mod operand_region;
mod snapshots;
mod offset;
pub(super) use offset::IntegerArithmetic;
mod discriminant;
pub(super) use discriminant::PresentField;
use propagation::{Building, Outgoing};
mod escape;
use escape::escape_tables;
mod results;
mod rows;
type LiveMasks = std::cell::OnceCell<Option<crate::compile::liveness::RegisterMasks>>;
pub use results::{Count, Extra};
use std::borrow::Cow;
use std::cell::RefCell;

/// The program set a function is solved in, and the function's global id there (`Flow::owner`).
type Owner<'a, 'b> = Option<(&'a ProgramSet<'b>, u32)>;

/// What the solve proved of one function: the frame on entry to each block (`None` where no path
/// reaches it) and the join of every word it returns.
pub struct Solved {
    /// Source function supplying the bytecode and lexical scopes.
    pub source: u32,
    /// Call version supplying version-local allocation sites.
    summary: u32,
    /// The same block boundaries used to propagate the facts.
    pub leaders: crate::bitset::BitSet,
    pub entries: Vec<Option<AbstractFrame>>,
    /// Entry facts for each reachable instruction.
    pub before: Vec<Option<Snapshot>>,
    pub returned: Slot,
    /// The join of the second result of every return (`Flow::extra_result`): bottom where no return has one.
    pub extra_result: Slot,
    /// The normal and abrupt exits the solve proves (`returned`, and what the function throws out of itself).
    pub exits: Exits,
    /// The kinds a handler binds, by the handler's target pc: the join of the kinds of every throw that enters it
    /// (`Flow::caught_targets`). A handler no throw enters has no entry.
    pub caught: Vec<(u32, quench_facts::thrown::Caught)>,
    pub count: Count,
    /// What the readers of each register observe of its value after each instruction (`demand`). The forward solve
    /// leaves it empty, where every reader observes its value whole; `demand::fold_all` fills it in a closed solve.
    pub demand: super::demand::Demands,
    /// The call edges of this function's rows the closed solve tests against a declared parameter type. Empty where
    /// no call is tested, and in an open solve, which realizes no call.
    pub edge_checks: Vec<super::edge_checks::EdgeCheck>,
}

/// The interpreter retains just the proofs it can fold into its records.
pub(super) struct Open {
    pub int32: Int32Facts,
    pub speculated: bool,
    unconstrained: Option<BitSet>,
}

/// Function data independent of the incoming frame and shared store.
/// A closed solve prepares it when a function first becomes reachable.
pub(super) struct Body<'code> {
    pub(super) code: Cow<'code, [WideInstruction]>,
    pub(super) blocks: Blocks,
    guarded: EntryPath,
    pub(super) constants: Constants,
    pub(super) demand: Demand<'code>,
    operand_region: Option<operand_region::Region>,
    masks: LiveMasks,
    induction: induction::Induction,
}

impl<'code> Body<'code> {
    #[cold]
    pub(super) fn new(
        function: &crate::bytecode::Function,
        context: DecodeContext<'_>,
        code: Cow<'code, [WideInstruction]>,
    ) -> Self {
        let blocks = Blocks::of(&Successors::of(function, &code), code.len());
        let guarded = EntryPath::prepare(&blocks, &code, context, !function.handlers.is_empty());
        let constants = Constants::collect(&code, context);
        let induction = induction::Induction::discover(
            &blocks,
            &code,
            context,
            &constants,
            usize::from(function.registers),
        );
        Self {
            code,
            blocks,
            guarded,
            constants,
            demand: Demand::Frame,
            operand_region: None,
            masks: LiveMasks::new(),
            induction,
        }
    }

    /// The same fixpoint as `solve`, with no program to realize calls in: it keeps the int32 facts
    /// `demand` asks for, and the `Solved` the placements of the allocations read (its `returned`
    /// and `exits`), without per-pc snapshots or block frames.
    #[cold]
    pub(super) fn solve_open(
        &self,
        stage: &mut Abstract,
        context: DecodeContext<'_>,
        entry: (u32, AbstractFrame),
    ) -> (Open, Solved) {
        let mut open = Open {
            int32: Int32Facts::new(self.code.len(), entry.1.slots.len(), self.demand),
            speculated: false,
            unconstrained: self.operand_region.filter(|_| stage.can_speculate())
                .map(|region| BitSet::new(region.end_block)),
        };
        let mut solved = Flow::new(self, context, stage, entry, Capture::Operands(&mut open)).solve();
        solved.entries = Vec::new();
        (open, solved)
    }

    /// Re-run the rows with fresh propagation state on each visit. The demand is not computed here: the closed solve
    /// runs it as a backward fold over the reached rows once every body is solved (`demand::fold_all`), reading the
    /// frames this solve records.
    #[cold]
    pub(super) fn solve(
        &self,
        stage: &mut Abstract,
        context: DecodeContext<'_>,
        entry: (u32, AbstractFrame),
        program: Option<(&ProgramSet<'_>, u32, &mut Calls)>,
    ) -> Solved {
        Flow::new(self, context, stage, entry, Capture::Snapshots(program)).solve()
    }
}

impl Solved {
    /// Only interpret an allocation offset in the body that created the site.
    pub(super) fn allocation_pc(&self, stage: &Abstract, site: super::abstract_stage::Site) -> Option<u32> {
        let (position, allocation) = stage.sites[site as usize];
        let super::abstract_objects::Position::Allocation(owner, at) = position else { return None };
        (owner == stage.allocation_owner(allocation, self.source, self.summary)).then_some(at)
    }
}

impl Flow<'_> {
    /// Both projections propagate the same rows. Only a closed solve keeps
    /// snapshots. Only an open solve publishes operand proofs.
    #[cold]
    fn solve(mut self) -> Solved {
        let entries = dataflow::solve(&mut self);
        Solved {
            source: self.entry.at.0,
            summary: self.stage.get_mut().readers.summary().unwrap_or(self.entry.at.0),
            leaders: self.blocks.leaders.clone(),
            entries,
            before: std::mem::take(&mut self.before),
            returned: self.returned,
            extra_result: self.extra_result,
            exits: Exits::of(self.returned, self.thrown, self.thrown_kinds),
            caught: self.caught_targets(),
            count: self.count,
            demand: super::demand::Demands::default(),
            edge_checks: Vec::new(),
        }
    }
}

/// Select exactly one destination for per-instruction proofs at construction.
enum Capture<'a> {
    Operands(&'a mut Open),
    Snapshots(Option<(&'a ProgramSet<'a>, u32, &'a mut Calls)>),
}

/// The dataflow problem of one function's blocks over the abstract frame.
struct Flow<'a> {
    code: &'a [WideInstruction],
    context: DecodeContext<'a>,
    blocks: &'a Blocks,
    end_block: usize,
    guarded: EntryPath,
    stage: RefCell<&'a mut Abstract>,
    entry: AbstractFrame,
    /// The driver consumes every edge of a transfer before running another.
    /// Only its current targets and their refined frames need storage.
    outgoing: Outgoing,
    induction: induction::Induction,
    returned: Slot,
    /// The join of the second result each return gives (`record_return`), bottom where none has one.
    extra_result: Slot,
    /// What the function throws out of itself: the values raised where no handler of their block catches them.
    thrown: Slot,
    /// The kinds of the values in `thrown` (`escape`).
    thrown_kinds: quench_facts::thrown::Caught,
    /// What each block's raises and throwing calls leave to its handlers (`escape`): the thrown value a catch binds.
    caught: Vec<Slot>,
    /// The kinds of each block's raises that reach a handler, none where none does (`escape`).
    caught_kinds: Vec<quench_facts::thrown::Caught>,
    /// Whether each block has a handler edge, derived once from the block structure (`escape_kinds`).
    handled: BitSet,
    count: Count,
    demand: Demand<'a>,
    masks: &'a LiveMasks,
    open: Option<&'a mut Open>,
    before: Vec<Option<Snapshot>>,
    /// The program set, this function's index in it, and the calls the solve realizes.
    program: Option<(&'a ProgramSet<'a>, u32, &'a mut Calls)>,
}

/// The frame a function is entered with: its constants, at the function's first position.
fn entry_frame(body: &Body<'_>, index: u32, entry: AbstractFrame) -> AbstractFrame {
    AbstractFrame {
        constants: body.constants.clone(),
        at: (index, body.operand_region.map_or(0, |region| region.start_pc)),
        ..entry
    }
}

impl<'a> Flow<'a> {
    #[cold]
    fn new(
        body: &'a Body<'_>,
        context: DecodeContext<'a>,
        stage: &'a mut Abstract,
        (index, entry): (u32, AbstractFrame),
        capture: Capture<'a>,
    ) -> Self {
        let Body { code, blocks, masks, induction, .. } = body;
        let (open, before, program) = match capture {
            Capture::Operands(out) => (Some(out), Vec::new(), None),
            Capture::Snapshots(program) => (None, vec![None; code.len()], program),
        };
        stage.allocation_prefix(index, blocks);
        let (handled, caught, caught_kinds) = escape_tables(blocks);
        Self {
            code,
            context,
            blocks,
            end_block: body.operand_region.map_or(blocks.ranges.len(), |region| region.end_block),
            guarded: body.guarded,
            stage: RefCell::new(stage),
            entry: entry_frame(body, index, entry),
            outgoing: Outgoing::default(),
            induction: induction.clone(),
            returned: Slot::UNSET,
            extra_result: Slot::UNSET,
            thrown: Slot::UNSET,
            thrown_kinds: quench_facts::thrown::Caught::NONE,
            caught,
            caught_kinds,
            handled,
            count: Count::Pending,
            masks,
            demand: body.demand,
            open,
            before,
            program,
        }
    }

    /// The program set this function is solved in, and the function's global id there.
    fn owner(&self) -> Option<(&'a ProgramSet<'a>, u32)> {
        let (set, _, _) = self.program.as_ref()?;
        Some((*set, self.entry.at.0))
    }

    /// The control the last instruction of `block` ends in, running every row of the block on
    /// `frame`.
    fn run(&mut self, block: usize, frame: &mut AbstractFrame) -> Option<AbstractControl> {
        let mut range = self.blocks.ranges[block].clone();
        range.start = range.start.max(self.entry.at.1 as usize);
        let end = range.end;
        let owner = self.owner();
        let mut control = None;
        let mut reaching = super::abstract_program::Reaching::new(range.start);
        let mut post = None;
        for pc in range {
            self.induction.refine_sum(pc, frame);
            self.begin_pc(frame, pc);
            control = step(
                self.stage.get_mut(),
                frame,
                &self.code[pc..],
                self.context,
                owner,
            );
            if matches!(control, Some(AbstractControl::Branch(AbstractCond::Unknown)))
                && let Some(taken) = self.offset_branch(pc, frame) {
                frame.effect = Some(Effect::Branch(taken));
                control = Some(AbstractControl::Branch(AbstractCond::of(taken)));
            }
            if let Some(proof) = frame.present.take() {
                frame.present = self.follow_read(pc, frame, proof);
            }
            self.escapes(block, pc, frame, control);
            self.literal_filled(frame, pc, end);
            self.settle_misses(frame, pc);
            let call = matches!(frame.effect, Some(Effect::Call(..) | Effect::SuperCall(_)));
            self.realize_effect(pc, frame);
            if self.open.is_none() {
                self.project_snapshot(pc, frame, &mut reaching, &mut post);
            }
            self.escape_callee(block, pc, call);
            if !self.resume(pc, frame) {
                return Some(AbstractControl::Raise(self.code[pc].result_register()));
            }
        }
        control
    }

    /// Clears what the previous instruction proved about the frame, records the entry facts of
    /// instruction `pc` (its int32 facts, and its snapshot where one is kept), and makes it the frame's position.
    fn begin_pc(&mut self, frame: &mut AbstractFrame, pc: usize) {
        frame.refinements.clear();
        frame.bounds.clear();
        frame.compared = super::abstract_frame::NOTHING_COMPARED;
        self.stage.get_mut().take_pending();
        self.stage.get_mut().missed();
        frame.at.1 = pc as u32;
        if let Some(open) = &mut self.open {
            open.int32.record(pc, frame, self.code[pc]);
        } else {
            self.before[pc] = Some(Snapshot::from(&*frame));
        }
    }

    /// A row that took a Stable fact (`speculated`) is retired where it would miss; any other
    /// row that may miss defines what the VM's general operation does there.
    fn settle_misses(&mut self, frame: &mut AbstractFrame, pc: usize) {
        let speculated = self.stage.get_mut().speculated();
        let missed = self.stage.get_mut().missed();
        if let Some(open) = &mut self.open {
            open.speculated |= speculated;
        }
        if missed && !speculated {
            self.missed_int(frame, pc);
        }
    }

    /// A row whose int32 path ran a guard the words did not decide (an overflow) may leave at its
    /// miss, where the VM's general operation defines the result as any Number: an int32 it
    /// defined is that Number too.
    #[cold]
    fn missed_int(&mut self, frame: &mut AbstractFrame, pc: usize) {
        let Some(register) = self.code[pc].defined_register() else {
            return;
        };
        let at = register.index();
        let Some(&slot) = frame.slots.get(at) else {
            return;
        };
        if slot.ty != crate::typed_ir::Type::NEVER && slot.ty.is_int32() {
            let general = Slot::of_type(crate::typed_ir::Type::NUMBER);
            frame.slots[at] = slot.join(self.stage.get_mut(), general);
        }
    }

    /// The edges `block` sends `out` along after ending in `control`: a decided branch only its
    /// taken side, each side narrowed by the refinements its row proved for it.
    #[cold]
    fn send(
        &mut self,
        block: usize,
        input: &AbstractFrame,
        out: &AbstractFrame,
        control: Option<AbstractControl>,
    ) {
        let mut outgoing = std::mem::take(&mut self.outgoing).begin();
        match control {
            Some(AbstractControl::Branch(condition)) => {
                self.branch_edges(block, out, condition, &mut outgoing)
            }
            Some(AbstractControl::Return(register)) => self.record_return(out, register),
            Some(AbstractControl::Raise(_)) => {}
            Some(AbstractControl::Table(entries)) => {
                self.table_edges(block, out, entries, &mut outgoing)
            }
            None | Some(AbstractControl::Jump) => self.normal_edges(block, out, &mut outgoing),
        }
        self.handler_edges(block, input, out, &mut outgoing);
        self.outgoing = outgoing.finish(block, &mut self.induction);
        if self.end_block < self.blocks.ranges.len() {
            self.outgoing.restrict(self.end_block);
        }
    }

    /// The sides of the branch ending `block` its `condition` may take, each sent `out` narrowed by
    /// what its row proved for that side.
    fn branch_edges(
        &self,
        block: usize,
        out: &AbstractFrame,
        condition: AbstractCond,
        outgoing: &mut Building,
    ) {
        let end = self.blocks.ranges[block].end;
        let target = self.blocks.block_of[self.code[end - 1].jump_target() as usize];
        for (taken, edge, to) in [
            (
                AbstractCond::False,
                Edge::Following,
                self.blocks.block_of[end],
            ),
            (AbstractCond::True, Edge::Target, target),
        ] {
            if condition != taken.not() {
                let send = outgoing.refine(to, out, edge);
                self.narrow_receiver(block, edge, send);
                send.present = self.present_field(block, out, send).or(send.present);
            }
        }
    }

    /// The entries of the branch table ending `block` its selector may pick, each sent `out` as the
    /// entry it names (`Edge::Entry`): the table's entries are the PCs `branch_table_entries` gives.
    fn table_edges(
        &self,
        block: usize,
        out: &AbstractFrame,
        entries: TableEntries,
        outgoing: &mut Building,
    ) {
        let pc = self.blocks.ranges[block].end - 1;
        let picks = branch_table_entries(pc, self.code[pc])
            .enumerate()
            .filter(|(index, _)| entries.contains(*index));
        for (index, entry) in picks {
            outgoing.refine(self.blocks.block_of[entry], out, Edge::Entry(index as u32));
        }
    }

    /// Every ordinary successor of `block`, sent `out`.
    fn normal_edges(
        &self,
        block: usize,
        out: &AbstractFrame,
        outgoing: &mut Building,
    ) {
        let kinds = self.blocks.targets[block]
            .iter()
            .zip(&self.blocks.kinds[block]);
        for (&target, _) in kinds.filter(|(_, kind)| **kind == ControlEdge::Normal) {
            outgoing.refine(target, out, Edge::Following);
        }
    }

    /// Every handler successor of `block`: the instruction a handler covers may raise before or
    /// after it writes, so the handler starts from the join of the block's input and output.
    #[cold]
    fn handler_edges(
        &mut self,
        block: usize,
        input: &AbstractFrame,
        out: &AbstractFrame,
        outgoing: &mut Building,
    ) {
        let kinds = self.blocks.targets[block]
            .iter()
            .zip(&self.blocks.kinds[block]);
        let thrown = self.caught[block];
        for (&target, _) in kinds.filter(|(_, kind)| **kind == ControlEdge::Handler) {
            let raised = outgoing.push(target, input);
            raised.join(self.stage.get_mut(), out);
            self.bind_caught(target, thrown, raised);
        }
    }

    /// Stores `thrown`, what the block's raises leave to the handler that enters `target`, in that handler's binding
    /// register (`Handler::slot`): the catch overwrites the register, so its slot is what is thrown. Solve-time only:
    /// reached from `handler_edges`, once per block the solve sends.
    #[cold]
    fn bind_caught(&self, target: usize, thrown: Slot, frame: &mut AbstractFrame) {
        let Some((set, source)) = self.owner() else {
            return;
        };
        let at = self.blocks.ranges[target].start as u32;
        let slot = set
            .record(source)
            .handlers
            .iter()
            .find(|handler| handler.target == at)
            .and_then(|handler| handler.slot);
        if let Some(ThrownValueSlot::Register(register)) = slot {
            frame.copies.forget(register);
            frame.slots[register.index()] = thrown;
        }
    }
}

/// A forward branch with a single-entry, untaken arm. Missing snapshots
/// alone are insufficient: a later predecessor could still reach the arm.
#[derive(Clone, Copy)]
struct Bypass {
    guard: usize,
    resume: usize,
}

impl Bypass {
    fn ending(blocks: &Blocks, code: &[WideInstruction], before: &[Option<Snapshot>], resume: usize) -> Option<Self> {
        use crate::bytecode::{ControlEdge, Op};
        let arm = blocks.block_of[resume.checked_sub(1)?];
        let guard = blocks.ranges[arm].start.checked_sub(1)?;
        let ins = code[guard];
        if ins.op() != Op::JumpBinaryFalse || ins.jump_target() as usize != resume
            || !matches!(before[guard].as_ref()?.effect, Some(Effect::Branch(true)))
            || before[guard + 1..resume].iter().any(Option::is_some) { return None }
        for (from, targets) in blocks.targets.iter().enumerate() {
            for (&to, &kind) in targets.iter().zip(&blocks.kinds[from]) {
                let target = blocks.ranges[to].start;
                if guard < target && target <= resume && (kind != ControlEdge::Normal
                    || !(guard..resume).contains(&(blocks.ranges[from].end - 1))) { return None }
            }
        }
        Some(Self { guard, resume })
    }

    /// Find the assignment immediately before the only live edge to a
    /// join. An unseen arm is safe to skip only when every external edge
    /// into it is already excluded by a decided branch.
    fn assignment(blocks: &Blocks, code: &[WideInstruction], before: &[Option<Snapshot>],
        entry: usize, resume: usize) -> Option<usize> {
        use crate::bytecode::Op;
        let prior = before.get(entry..resume)?.iter().rposition(Option::is_some)? + entry;
        if prior + 1 == resume && code[prior].op() != Op::Jump {
            return linear(blocks, code, before, resume).then_some(prior)
        }
        let jump = code[prior];
        if jump.op() != Op::Jump || jump.jump_target() as usize != resume
            || before[prior].as_ref()?.effect.is_some() || blocks.leaders.contains(prior)
            || prior <= entry { return None }
        for (from, targets) in blocks.targets.iter().enumerate() {
            let at = blocks.ranges[from].end - 1;
            for (&to, &kind) in targets.iter().zip(&blocks.kinds[from]) {
                let target = blocks.ranges[to].start;
                if target <= prior || target > resume { continue }
                if kind != ControlEdge::Normal || at >= resume { return None }
                if at < prior && !excluded_jump(code, before, at, Some(target)) { return None }
            }
        }
        Some(prior - 1)
    }

    /// Only a direct own-field guard may temporarily overwrite the
    /// initializer register before an immediately following projection.
    fn literal(self, code: &[WideInstruction], rows: &[Option<Snapshot>], stage: &Abstract) -> Option<usize> {
        use crate::staged::abstract_program::Store;
        let make = self.guard.checked_sub(2)?;
        let (store, _) = Store::literal_child(stage, make, code[make],
            rows[make].as_ref()?, rows[make + 1].as_ref()?)?;
        let dst = store.matches(stage, code[make + 1], rows[make + 1].as_ref()?)?;
        let guard = code[self.guard];
        if guard.operand_b().register_index() != Some(dst) || guard.operand_c().constant_index().is_none() {
            return None
        }
        let next = code[self.resume];
        (next.op() == crate::bytecode::Op::GetField && next.register_b() != dst
            && next.defined_register()? == dst).then_some(make)
    }

    fn skips(self, pc: usize) -> bool { (self.guard..self.resume).contains(&pc) }
}

fn excluded_jump(code: &[WideInstruction], before: &[Option<Snapshot>], at: usize, target: Option<usize>) -> bool {
    let ins = code[at];
    ins.op() == crate::bytecode::Op::JumpBinaryFalse && target.is_none_or(|to| ins.jump_target() as usize == to)
        && matches!(before[at].as_ref().and_then(|row| row.effect), Some(Effect::Branch(false)))
}

/// A decided comparison leaves only its normal fallthrough edge.
/// Keep unseen predecessors during solving: they may still become live.
pub(super) fn linear(blocks: &Blocks, code: &[WideInstruction], before: &[Option<Snapshot>], pc: usize) -> bool {
    let target = blocks.block_of[pc];
    let mut fallthrough = false;
    for (from, edges) in blocks.targets.iter().enumerate() {
        for (&to, &kind) in edges.iter().zip(&blocks.kinds[from]) {
            if to != target { continue }
            let at = blocks.ranges[from].end - 1;
            if kind != ControlEdge::Normal || at >= pc { return false }
            if before[at].is_none() && Bypass::ending(blocks, code, before, at + 1).is_some() {
                continue
            }
            if at + 1 == pc {
                fallthrough = edges.len() == 1 || excluded_jump(code, before, at, None);
            } else if !excluded_jump(code, before, at, Some(pc)) {
                return false;
            }
        }
    }
    fallthrough
}
