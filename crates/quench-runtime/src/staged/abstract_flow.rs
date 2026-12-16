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
mod discriminant;
pub(super) use discriminant::PresentField;
use propagation::refined;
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
    /// Source function whose rows produced this summary. Several residual
    /// bodies can share it, including its scopes and allocation sites.
    pub source: u32,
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
}

/// Function data independent of the incoming frame and shared store.
/// A closed solve prepares it when a function first becomes reachable.
pub(super) struct Body<'code> {
    pub(super) code: Cow<'code, [WideInstruction]>,
    pub(super) blocks: Blocks,
    guarded: EntryPath,
    pub(super) constants: Constants,
    pub(super) demand: Demand<'code>,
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
            int32: Int32Facts::new(self.code.len(), entry.1.slots.len()),
            speculated: false,
        };
        let mut solved = self.solve_with(stage, context, entry, &mut open, None, Vec::new());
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
        (index, entry): (u32, AbstractFrame),
        program: Option<(&ProgramSet<'_>, u32, &mut Calls)>,
    ) -> Solved {
        let mut open = Open {
            int32: Int32Facts::new(self.code.len(), entry.slots.len()),
            speculated: false,
        };
        let before = vec![None; self.code.len()];
        self.solve_with(stage, context, (index, entry), &mut open, program, before)
    }

    /// The fixpoint of the blocks over `entry`, recording the proofs into `open`. `program` realizes the calls it
    /// makes, and `before` keeps the entry snapshot of each instruction it fills (empty where none are kept).
    #[cold]
    fn solve_with(
        &self,
        stage: &mut Abstract,
        context: DecodeContext<'_>,
        (index, entry): (u32, AbstractFrame),
        open: &mut Open,
        program: Option<(&ProgramSet<'_>, u32, &mut Calls)>,
        before: Vec<Option<Snapshot>>,
    ) -> Solved {
        let mut flow = Flow::new(self, context, stage, (index, entry));
        flow.before = before;
        flow.program = program;
        flow.open = Some(open);
        let entries = dataflow::solve(&mut flow);
        Solved {
            source: index,
            leaders: self.blocks.leaders.clone(),
            entries,
            before: std::mem::take(&mut flow.before),
            returned: flow.returned,
            extra_result: flow.extra_result,
            exits: Exits::of(flow.returned, flow.thrown, flow.thrown_kinds),
            caught: flow.caught_targets(),
            count: flow.count,
            demand: super::demand::Demands::default(),
            edge_checks: Vec::new(),
        }
    }
}

/// The dataflow problem of one function's blocks over the abstract frame.
struct Flow<'a> {
    code: &'a [WideInstruction],
    context: DecodeContext<'a>,
    blocks: &'a Blocks,
    guarded: EntryPath,
    stage: RefCell<&'a mut Abstract>,
    entry: AbstractFrame,
    /// The driver consumes every edge of a transfer before running another.
    /// Only its current targets and their refined frames need storage.
    edges: Vec<usize>,
    sent: Vec<AbstractFrame>,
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
        at: (index, 0),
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
    ) -> Self {
        let Body {
            code,
            blocks,
            masks,
            induction,
            ..
        } = body;
        stage.allocation_prefix(index, blocks);
        let (handled, caught, caught_kinds) = escape_tables(blocks);
        Self {
            code,
            context,
            blocks,
            guarded: body.guarded,
            stage: RefCell::new(stage),
            entry: entry_frame(body, index, entry),
            edges: Vec::new(),
            sent: Vec::new(),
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
            open: None,
            before: Vec::new(),
            program: None,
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
        let range = self.blocks.ranges[block].clone();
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
            if let Some(proof) = frame.present.take() {
                frame.present = self.follow_read(pc, frame, proof);
            }
            self.escapes(block, pc, frame, control);
            self.literal_filled(frame, pc, end);
            self.settle_misses(frame, pc);
            let call = matches!(frame.effect, Some(Effect::Call(..) | Effect::SuperCall(_)));
            self.realize_effect(pc, frame);
            self.initial_field(pc, frame, &reaching);
            self.method_effects(pc, frame, &mut post);
            if let Some(proof) = reaching.step(self.stage.get_mut(), self.entry.at.0, pc, self.code, &self.before)
            {
                proof.apply(&mut frame.slots);
            }
            self.escape_callee(block, pc, call);
            if !self.resume(pc, frame) {
                return Some(AbstractControl::Raise(self.code[pc].result_register()));
            }
        }
        control
    }

    fn method_effects(&mut self, pc: usize, frame: &mut AbstractFrame, post: &mut Option<super::abstract_program::Post>) {
        let Some((_, _, calls)) = self.program.as_ref() else { return };
        let Some(Some(row)) = self.before.get(pc) else { return };
        if let Some(effect) = post.take() {
            *post = effect.step(calls, self.stage.get_mut(), self.code[pc], row, frame);
        }
        if let Some(Effect::Direct(id)) = row.effect {
            *post = calls.post(self.stage.get_mut(), self.code, &self.before, &self.blocks.leaders, pc, self.context, id);
        }
    }

    fn initial_field(&mut self, pc: usize, frame: &mut AbstractFrame, reaching: &super::abstract_program::Reaching) {
        if self.code[pc].op() != crate::bytecode::Op::GetField || self.stage.get_mut().escaped() { return }
        let value = reaching.initial(self.stage.get_mut(), self.entry.at.0, pc, self.code, &self.before)
            .or_else(|| self.fresh_field(pc, frame));
        if let Some((dst, value)) = value {
            frame.slots[dst.index()] = value;
            frame.present = None;
        }
    }

    #[cold]
    fn receiver_field(&mut self, pc: usize, frame: &AbstractFrame) -> Option<(crate::bytecode::Register, Slot)> {
        let path = self.guarded.at(pc, self.code, self.context)?;
        let (set, _, calls) = self.program.as_ref()?;
        let stage = self.stage.get_mut();
        if matches!(self.code[pc].field_lookup(), Some(crate::bytecode::FieldLookup::Site(_))) {
            return super::abstract_program::nested_field(stage, set, self.entry.at.0, calls,
                path, &mut self.before, &frame.stored);
        }
        super::abstract_program::entry_field(calls, stage, path, &self.before, &frame.stored)
    }

    fn fresh_field(&mut self, pc: usize, frame: &AbstractFrame) -> Option<(crate::bytecode::Register, Slot)> {
        if let Some(read) = self.receiver_field(pc, frame) { return Some(read) }
        let (_, _, calls) = self.program.as_ref()?;
        if pc == 0 || self.blocks.leaders.contains(pc) { return None }
        let rows = self.before.get(pc - 1..=pc)?;
        calls.initial_read(self.stage.get_mut(), self.entry.at.0, pc - 1, [self.code[pc - 1], self.code[pc]], rows)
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
            open.int32.record(pc, frame, self.demand, self.code[pc]);
        }
        if let Some(before) = self.before.get_mut(pc) {
            *before = Some(Snapshot::from(&*frame));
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
        let mut edges = std::mem::take(&mut self.edges);
        let mut sent = std::mem::take(&mut self.sent);
        edges.clear();
        sent.clear();
        let mut push = |target: usize, frame: AbstractFrame| {
            edges.push(target);
            sent.push(frame);
        };
        match control {
            Some(AbstractControl::Branch(condition)) => {
                self.branch_edges(block, out, condition, &mut push)
            }
            Some(AbstractControl::Return(register)) => self.record_return(out, register),
            Some(AbstractControl::Raise(_)) => {}
            Some(AbstractControl::Table(entries)) => {
                self.table_edges(block, out, entries, &mut push)
            }
            None | Some(AbstractControl::Jump) => self.normal_edges(block, out, &mut push),
        }
        self.handler_edges(block, input, out, &mut push);
        self.induction.send(block, &edges, &mut sent);
        self.edges = edges;
        self.sent = sent;
    }

    /// The sides of the branch ending `block` its `condition` may take, each sent `out` narrowed by
    /// what its row proved for that side.
    fn branch_edges(
        &self,
        block: usize,
        out: &AbstractFrame,
        condition: AbstractCond,
        push: &mut impl FnMut(usize, AbstractFrame),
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
                let mut send = refined(out, edge);
                self.narrow_receiver(block, edge, &mut send);
                send.present = self.present_field(block, out, &send);
                push(to, send);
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
        push: &mut impl FnMut(usize, AbstractFrame),
    ) {
        let pc = self.blocks.ranges[block].end - 1;
        let picks = branch_table_entries(pc, self.code[pc])
            .enumerate()
            .filter(|(index, _)| entries.contains(*index));
        for (index, entry) in picks {
            push(
                self.blocks.block_of[entry],
                refined(out, Edge::Entry(index as u32)),
            );
        }
    }

    /// Every ordinary successor of `block`, sent `out`.
    fn normal_edges(
        &self,
        block: usize,
        out: &AbstractFrame,
        push: &mut impl FnMut(usize, AbstractFrame),
    ) {
        let kinds = self.blocks.targets[block]
            .iter()
            .zip(&self.blocks.kinds[block]);
        for (&target, _) in kinds.filter(|(_, kind)| **kind == ControlEdge::Normal) {
            push(target, refined(out, Edge::Following));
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
        push: &mut impl FnMut(usize, AbstractFrame),
    ) {
        let kinds = self.blocks.targets[block]
            .iter()
            .zip(&self.blocks.kinds[block]);
        let thrown = self.caught[block];
        for (&target, _) in kinds.filter(|(_, kind)| **kind == ControlEdge::Handler) {
            let mut raised = input.successor();
            raised.join(self.stage.get_mut(), out);
            self.bind_caught(target, thrown, &mut raised);
            push(target, raised);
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
