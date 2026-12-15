//! The abstract solve of one function within its program's (`abstract_program`): every instruction's staged row run on the abstract stage
//! (`abstract_stage`) over the abstract frame (`abstract_frame`), block by block to the fixpoint
//! (`dataflow::solve`). A branch sends only the edges its condition may take, each refined by the
//! types its row proved for that edge, so the facts the projection is given are the rows' own
//! outcomes and no transfer function is written for any opcode (Van Horn and Might, "Abstracting
//! Abstract Machines", ICFP 2010; Cousot and Cousot, POPL 1977, for the widening at joins).

use super::abstract_calls::{realize, realize_super};
use super::abstract_frame::{AbstractControl, AbstractFrame, Constants, Effect, Slot, Snapshot, TableEntries};
use super::int32_facts::{Demand, Int32Facts};
use super::abstract_program::Calls;
use super::exits::Exits;
use super::abstract_stage::{Abstract, AbstractValue};
use super::abstract_word::AbstractCond;
use super::{DecodeContext, Edge, Operation};
use rows::step;
use crate::bytecode::{
    ControlEdge, Successors, ThrownValueSlot, WideInstruction,
    branch_table_entries,
};
use crate::compile::aot_facts::Blocks;
use crate::staged::program_set::ProgramSet;
use crate::dataflow;

mod induction;
mod propagation;
use propagation::refined;
mod escape;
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
    /// The normal and abrupt exits the solve proves (`returned`, and what the function throws out of itself).
    pub exits: Exits,
    /// The kinds a handler binds, by the handler's target pc: the join of the kinds of every throw that enters it
    /// (`Flow::caught_targets`). A handler no throw enters has no entry.
    pub caught: Vec<(u32, quench_facts::thrown::Caught)>,
    pub count: Count,
    /// What the readers of each register observe of its value after each instruction (`demand`). An open solve
    /// computes none, so every reader observes its value whole.
    pub demand: super::demand::Demands,
    /// The call edges of this function's rows the closed solve tests against a declared parameter type. Empty where
    /// no call is tested, and in an open solve, which realizes no call.
    pub edge_checks: Vec<super::edge_checks::EdgeCheck>,
}

/// The interpreter retains just the proofs it can fold into its records.
pub(super) struct Open {
    pub int32: Int32Facts,
    pub speculated: bool,
    demand: Demand,
}

/// Function data independent of the incoming frame and shared store.
/// A closed solve prepares it when a function first becomes reachable.
pub(super) struct Body<'code> {
    code: Cow<'code, [WideInstruction]>,
    blocks: Blocks,
    constants: Constants,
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
        let constants = Constants::collect(&code, context);
        let induction = induction::Induction::discover(&blocks, &code, context, &constants, usize::from(function.registers));
        Self { code, blocks, constants, masks: LiveMasks::new(), induction }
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
        demand: Demand,
    ) -> (Open, Solved) {
        let index = entry.0;
        let mut open = Open {
            int32: Int32Facts::new(self.code.len(), entry.1.slots.len()),
            speculated: false,
            demand,
        };
        let mut flow = Flow::new(self, context, stage, entry);
        flow.open = Some(&mut open);
        dataflow::solve(&mut flow);
        let solved = Solved {
            source: index,
            leaders: self.blocks.leaders.clone(),
            entries: Vec::new(),
            before: Vec::new(),
            returned: flow.returned,
            exits: Exits::of(flow.returned, flow.thrown, flow.thrown_kinds),
            caught: flow.caught_targets(),
            count: flow.count,
            demand: super::demand::Demands::default(),
            edge_checks: Vec::new(),
        };
        (open, solved)
    }

    /// Re-run the rows with fresh propagation state on each visit. The closed solve records every
    /// register's int32 and exact-integer proof, which the demands run after the forward solve read.
    #[cold]
    pub(super) fn solve(
        &self,
        stage: &mut Abstract,
        context: DecodeContext<'_>,
        (index, entry): (u32, AbstractFrame),
        program: Option<(&ProgramSet<'_>, u32, &mut Calls)>,
    ) -> Solved {
        let registers = entry.slots.len();
        let handled = self.blocks.kinds.iter().flatten().any(|kind| *kind == ControlEdge::Handler);
        let mut open = Open {
            int32: Int32Facts::new(self.code.len(), registers),
            speculated: false,
            demand: Demand::Frame,
        };
        let (entries, before, returned, thrown, kinds, caught, count) = {
            let mut flow = Flow::new(self, context, stage, (index, entry));
            flow.before = vec![None; self.code.len()];
            flow.program = program;
            flow.open = Some(&mut open);
            let entries = dataflow::solve(&mut flow);
            let caught = flow.caught_targets();
            let kinds = flow.thrown_kinds;
            (entries, std::mem::take(&mut flow.before), flow.returned, flow.thrown, kinds, caught, flow.count)
        };
        // The demands run after the forward solve, so an additive op passes its result's demand to its operands only where
        // the int32 facts prove them exact integers.
        let demand = super::demand::demands(&self.code, registers, context, handled, &open.int32);
        Solved {
            source: index,
            leaders: self.blocks.leaders.clone(),
            entries,
            before,
            returned,
            exits: Exits::of(returned, thrown, kinds),
            caught,
            count,
            demand,
            edge_checks: Vec::new(),
        }
    }
}

/// The dataflow problem of one function's blocks over the abstract frame.
struct Flow<'a> {
    code: &'a [WideInstruction],
    context: DecodeContext<'a>,
    blocks: &'a Blocks,
    stage: RefCell<&'a mut Abstract>,
    entry: AbstractFrame,
    /// The driver consumes every edge of a transfer before running another.
    /// Only its current targets and their refined frames need storage.
    edges: Vec<usize>,
    sent: Vec<AbstractFrame>,
    induction: induction::Induction,
    returned: Slot,
    /// What the function throws out of itself: the values raised where no handler of their block catches them.
    thrown: Slot,
    /// The kinds of the values in `thrown` (`escape`).
    thrown_kinds: quench_facts::thrown::Caught,
    /// What each block's raises and throwing calls leave to its handlers (`escape`): the thrown value a catch binds.
    caught: Vec<Slot>,
    /// The kinds of each block's raises that reach a handler, none where none does (`escape`).
    caught_kinds: Vec<quench_facts::thrown::Caught>,
    count: Count,
    masks: &'a LiveMasks,
    open: Option<&'a mut Open>,
    before: Vec<Option<Snapshot>>,
    /// The program set, this function's index in it, and the calls the solve realizes.
    program: Option<(&'a ProgramSet<'a>, u32, &'a mut Calls)>,
}

impl<'a> Flow<'a> {
    #[cold]
    fn new(
        body: &'a Body<'_>,
        context: DecodeContext<'a>,
        stage: &'a mut Abstract,
        (index, entry): (u32, AbstractFrame),
    ) -> Self {
        let Body { code, blocks, masks, induction, .. } = body;
        stage.allocation_prefix(index, blocks);
        Self {
            code,
            context,
            blocks,
            stage: RefCell::new(stage),
            entry: AbstractFrame {
                constants: body.constants.clone(),
                at: (index, 0),
                ..entry
            },
            edges: Vec::new(),
            sent: Vec::new(),
            induction: induction.clone(),
            returned: Slot::UNSET,
            thrown: Slot::UNSET,
            thrown_kinds: quench_facts::thrown::Caught::NONE,
            caught: vec![Slot::UNSET; blocks.ranges.len()],
            caught_kinds: vec![quench_facts::thrown::Caught::NONE; blocks.ranges.len()],
            count: Count::Pending,
            masks,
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
        for pc in range {
            frame.refinements.clear();
            frame.bounds.clear();
            frame.compared = super::abstract_frame::NOTHING_COMPARED;
            self.stage.get_mut().take_pending();
            self.stage.get_mut().missed();
            frame.at.1 = pc as u32;
            if let Some(open) = &mut self.open {
                open.int32.record(pc, frame, open.demand, self.code[pc]);
            }
            if let Some(before) = self.before.get_mut(pc) {
                *before = Some(Snapshot::from(&*frame));
            }
            control = step(self.stage.get_mut(), frame, &self.code[pc..], self.context, owner);
            self.escapes(block, frame, control);
            self.literal_filled(frame, pc, end);
            // A row that took a Stable fact (`speculated`) is retired where it would miss; any other
            // row that may miss defines what the VM's general operation does there.
            let speculated = self.stage.get_mut().speculated();
            let missed = self.stage.get_mut().missed();
            if let Some(open) = &mut self.open {
                open.speculated |= speculated;
            }
            if missed && !speculated {
                self.missed_int(frame, pc);
            }
            let call = matches!(frame.effect, Some(Effect::Call(..) | Effect::SuperCall(_)));
            self.realize_effect(pc, frame);
            self.escape_callee(block, pc, call);
            if !self.resume(pc, frame) {
                return Some(AbstractControl::Raise(self.code[pc].result_register()));
            }
        }
        control
    }

    /// An array literal its block's definitions fill below its length holds every element below it
    /// (`Abstract::made_dense`): its records are made with them, before code may read one.
    fn literal_filled(&mut self, frame: &AbstractFrame, pc: usize, end: usize) {
        let make = self.code[pc];
        if make.op() != crate::bytecode::Op::MakeArray {
            return;
        }
        if let Some(length) = super::allocation::literal_defined(make, &self.code[pc + 1..end]) {
            self.stage.get_mut().made_dense(frame.slot(make.result_register()), length);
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
            None |
            Some(AbstractControl::Jump { .. }) => self.normal_edges(block, out, &mut push),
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
            (AbstractCond::False, Edge::Following, self.blocks.block_of[end]),
            (AbstractCond::True, Edge::Target, target),
        ] {
            if condition != taken.not() {
                push(to, refined(out, edge));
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
        let handlers: Vec<usize> = kinds
            .filter(|(_, kind)| **kind == ControlEdge::Handler)
            .map(|(&target, _)| target)
            .collect();
        let thrown = self.caught[block];
        for target in handlers {
            let mut raised = input.clone();
            raised.join(self.stage.get_mut(), out);
            raised.refinements.clear();
            raised.bounds.clear();
            self.bind_caught(target, thrown, &mut raised);
            push(target, raised);
        }
    }

    /// Stores `thrown`, what the block's raises leave to the handler that enters `target`, in that handler's binding
    /// register (`Handler::slot`): the catch overwrites the register, so its slot is what is thrown.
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
            frame.slots[usize::from(register)] = thrown;
        }
    }
}

/// The effect of an instruction no row ran: what it reads is released (`Abstract::release`), what it writes
/// is any word, and the cells its effect row reaches (`Abstract::escape_by`).
#[cold]
fn unknown(stage: &mut Abstract, frame: &mut AbstractFrame, instruction: WideInstruction) {
    let read: Vec<Slot> = match crate::bytecode::unfold::read_registers(instruction) {
        Ok(registers) => registers
            .into_iter()
            .map(|register| frame.slot(register))
            .collect(),
        Err(_) => frame.slots.iter().copied().chain([frame.this]).collect(),
    };
    stage.release(read);
    for register in instruction.written_registers() {
        frame.write(stage, register, Slot::ANY.value, Slot::ANY.ty);
    }
    stage.escape_by(crate::staged::op_summary::effects_of_op(instruction.op()));
}

/// The staged operation of `instruction`, as the interpreter's plan decodes it (`FunctionPlan`): a
/// literal and a proved name read under the abstract stage's proof, which holds nothing; any other
/// under `context`; an instruction no row decodes, the allocation it makes of the instructions
/// `following` it, where it makes one.
fn decoded(
    (instruction, following): (WideInstruction, &[WideInstruction]),
    context: DecodeContext<'_>,
    discard: bool,
) -> Option<Operation<AbstractValue, ()>> {
    let staged = Operation::decode_projected(instruction, context, ((), ()), discard);
    staged.or_else(|| {
        let (destination, allocation) = super::Allocation::decode(instruction, following)?;
        let allocate = Operation::Allocate {
            destination,
            allocation,
            proof: (),
        };
        Some(allocate)
    })
}
