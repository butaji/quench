//! The abstract solve of one function within its program's (`abstract_program`): every instruction's staged row run on the abstract stage
//! (`abstract_stage`) over the abstract frame (`abstract_frame`), block by block to the fixpoint
//! (`dataflow::solve`). A branch sends only the edges its condition may take, each refined by the
//! types its row proved for that edge, so the facts the projection is given are the rows' own
//! outcomes and no transfer function is written for any opcode (Van Horn and Might, "Abstracting
//! Abstract Machines", ICFP 2010; Cousot and Cousot, POPL 1977, for the widening at joins).

use super::abstract_calls::realize;
use super::abstract_frame::{AbstractControl, AbstractFrame, Constants, Effect, Slot, Snapshot, TableEntries};
use super::int32_facts::{Demand, Int32Facts};
use super::abstract_program::Calls;
use super::exits::Exits;
use super::abstract_stage::{Abstract, AbstractValue};
use super::abstract_word::AbstractCond;
use super::{DecodeContext, Edge, Frame, Operation, Step};
use crate::bytecode::{
    ControlEdge, ResidualProgram, Successors, WideInstruction,
    branch_table_entries,
};
use crate::compile::aot_facts::Blocks;
use crate::dataflow;

mod propagation;
mod results;
type LiveMasks = std::cell::OnceCell<Option<crate::compile::liveness::RegisterMasks>>;
pub use results::{Count, Extra};
use std::borrow::Cow;
use std::cell::RefCell;

/// What the solve proved of one function: the frame on entry to each block (`None` where no path
/// reaches it) and the join of every word it returns.
#[derive(Clone)]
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
    pub count: Count,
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
}

impl<'code> Body<'code> {
    #[cold]
    pub(super) fn new(
        function: &crate::bytecode::Function,
        context: DecodeContext<'_>,
        code: Cow<'code, [WideInstruction]>,
    ) -> Self {
        let blocks = Blocks::of(&Successors::of(function, &code), code.len());
        let constants = constants(&code, context);
        Self { code, blocks, constants, masks: LiveMasks::new() }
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
            exits: Exits::of(flow.returned, flow.thrown),
            count: flow.count,
        };
        (open, solved)
    }

    /// Re-run the rows with fresh propagation state on each visit.
    #[cold]
    pub(super) fn solve(
        &self,
        stage: &mut Abstract,
        context: DecodeContext<'_>,
        (index, entry): (u32, AbstractFrame),
        program: (&ResidualProgram, u32, &mut Calls),
    ) -> Solved {
        let mut flow = Flow::new(self, context, stage, (index, entry));
        flow.before = vec![None; self.code.len()];
        flow.program = Some(program);
        Solved {
            source: index,
            leaders: self.blocks.leaders.clone(),
            entries: dataflow::solve(&mut flow),
            before: flow.before,
            returned: flow.returned,
            exits: Exits::of(flow.returned, flow.thrown),
            count: flow.count,
        }
    }
}

/// Every constant operand of `code` the decode `context` types, so the rows read it as the frame
/// holds its constant table (`ArithFrame::constant_operand`).
#[cold]
fn constants(code: &[WideInstruction], context: DecodeContext<'_>) -> Constants {
    use crate::bytecode::InstructionField;
    let mut typed = Vec::new();
    for instruction in code {
        for &field in InstructionField::ALL {
            let Some(index) = instruction.operand_in(field).and_then(|op| op.constant_index()) else {
                continue;
            };
            let index = usize::from(index);
            if index >= typed.len() {
                typed.resize(index + 1, None);
            }
            if typed[index].is_none() {
                typed[index] = context.constant(index);
            }
        }
    }
    Constants(typed.into())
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
    returned: Slot,
    /// What the function throws out of itself: the values raised where no handler of their block catches them.
    thrown: Slot,
    count: Count,
    masks: &'a LiveMasks,
    open: Option<&'a mut Open>,
    before: Vec<Option<Snapshot>>,
    /// The program, this function's index in it, and the calls the solve realizes.
    program: Option<(&'a ResidualProgram, u32, &'a mut Calls)>,
}

impl<'a> Flow<'a> {
    #[cold]
    fn new(
        body: &'a Body<'_>,
        context: DecodeContext<'a>,
        stage: &'a mut Abstract,
        (index, entry): (u32, AbstractFrame),
    ) -> Self {
        let Body { code, blocks, masks, .. } = body;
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
            returned: Slot::UNSET,
            thrown: Slot::UNSET,
            count: Count::Pending,
            masks,
            open: None,
            before: Vec::new(),
            program: None,
        }
    }

    /// The control the last instruction of `block` ends in, running every row of the block on
    /// `frame`.
    fn run(&mut self, block: usize, frame: &mut AbstractFrame) -> Option<AbstractControl> {
        let range = self.blocks.ranges[block].clone();
        let end = range.end;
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
            } else {
                self.before[pc] = Some(Snapshot::from(&*frame));
            }
            control = step(self.stage.get_mut(), frame, &self.code[pc..], self.context);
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
            let call = matches!(frame.effect, Some(Effect::Call(..)));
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
        let at = usize::from(register);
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
            _ => self.normal_edges(block, out, &mut push),
        }
        self.handler_edges(block, input, out, &mut push);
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
        for target in handlers {
            let mut raised = input.clone();
            raised.join(self.stage.get_mut(), out);
            raised.refinements.clear();
            raised.bounds.clear();
            push(target, raised);
        }
    }
}

/// `out` sent along `edge`: the registers its row proved a narrower type of there.
fn refined(out: &AbstractFrame, edge: Edge) -> AbstractFrame {
    let mut frame = out.clone();
    let proved = std::mem::take(&mut frame.refinements);
    for (register, ty, _) in proved.into_iter().filter(|refinement| refinement.2 == edge) {
        frame.narrow(register, ty);
    }
    let bounded = std::mem::take(&mut frame.bounds);
    for (register, reals, _) in bounded.into_iter().filter(|bound| bound.2 == edge) {
        frame.bound(register, reals);
    }
    frame
}

/// Runs the staged row of `instruction` on `frame`: the control it ends in, if any. An instruction
/// that returns its result (`split_return`) runs as the same operation, then returns the register
/// it wrote.
fn step(
    stage: &mut Abstract,
    frame: &mut AbstractFrame,
    code: &[WideInstruction],
    context: DecodeContext<'_>,
) -> Option<AbstractControl> {
    let (instruction, returning) = code[0].split_return();
    let control = row(stage, frame, (instruction, &code[1..]), context);
    match returning {
        true => Some(AbstractControl::Return(instruction.result_register())),
        false => control,
    }
}

/// The control the staged row of `instruction` ends in. A row the stage cannot run defines any
/// word in every register the instruction writes, and a heap write it may have made reaches every
/// cell (`Abstract::escape`).
fn row(
    stage: &mut Abstract,
    frame: &mut AbstractFrame,
    (instruction, following): (WideInstruction, &[WideInstruction]),
    context: DecodeContext<'_>,
) -> Option<AbstractControl> {
    // In a bare realm the primary result is defined even for zero results
    // (nil). Analyze that channel separately. Emit still needs the count
    // proof computed from all reachable effects after convergence.
    let discard = stage.bare.is_some() || stage.unobserved_return_count(frame.at.0);
    let stepped = decoded((instruction, following), context, discard)
        .map(|operation| super::step(stage, frame, operation))
        // An equality the Number relation leaves (a test of objects, `null`, a Boolean) is the
        // Equality row's, as a tier's equality row takes it.
        .filter(|step| !matches!(step, Step::Unresolved))
        .or_else(|| {
            Operation::decode_equality(instruction)
                .map(|operation| super::step(stage, frame, operation))
        });
    match stepped {
        Some(Step::Control(control)) => Some(control),
        // A row defines its registers itself; its word is the interpreter's to ignore too.
        Some(Step::Value(_)) => None,
        Some(Step::Unresolved) | None => {
            unknown(stage, frame, instruction);
            None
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
    stage.escape_by(instruction.op().effect());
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
        Some(Operation::Allocate {
            destination,
            allocation,
            proof: (),
        })
    })
}
