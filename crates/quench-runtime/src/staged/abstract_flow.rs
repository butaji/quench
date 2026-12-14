//! The abstract solve of one function within its program's (`abstract_program`): every instruction's staged row run on the abstract stage
//! (`abstract_stage`) over the abstract frame (`abstract_frame`), block by block to the fixpoint
//! (`dataflow::solve`). A branch sends only the edges its condition may take, each refined by the
//! types its row proved for that edge, so the facts the projection is given are the rows' own
//! outcomes and no transfer function is written for any opcode (Van Horn and Might, "Abstracting
//! Abstract Machines", ICFP 2010; Cousot and Cousot, POPL 1977, for the widening at joins).

use super::abstract_calls::realize;
use super::abstract_frame::{AbstractControl, AbstractFrame, Constants, Slot, TableEntries};
use super::int32_facts::Int32Facts;
use super::abstract_program::Calls;
use super::abstract_stage::{Abstract, AbstractValue};
use super::abstract_word::AbstractCond;
use super::{DecodeContext, Edge, Frame, Operation, Step};
use crate::bytecode::{
    ControlEdge, Decoder, ResidualProgram, Successors, WideInstruction,
    branch_table_entries,
};
use crate::compile::aot_facts::Blocks;
use crate::dataflow::{self, Dataflow, widens_at};
use std::cell::RefCell;

/// What the solve proved of one function: the frame on entry to each block (`None` where no path
/// reaches it) and the join of every word it returns.
#[derive(Clone)]
pub struct Solved {
    pub entries: Vec<Option<AbstractFrame>>,
    /// Which registers hold an int32 before each instruction at the fixpoint, and which
    /// instructions a path reaches. Bits, not frames: a frame per instruction is the solve's
    /// largest allocation by far and its readers want only these.
    pub int32: Int32Facts,
    /// The frame before each instruction at the fixpoint (`None` where no path reaches it), which the closed
    /// projection reads (`solve`, with a program); the open solve keeps none, since its readers want only `int32`.
    pub before: Vec<Option<AbstractFrame>>,
    pub returned: Slot,
    /// The instructions whose rows took a Stable fact (`Abstract::speculated`): every fact the
    /// solve derived through them holds until the interpreter retires the speculation.
    pub speculated: Vec<u32>,
}

/// The open-world solve of `function` (index `index` of its program), as the interpreter runs it:
/// entered with `entry`, on `stage` (`Abstract::open`), every call's result any word. One fact
/// engine serves the interpreter's views and the closed projection (`solve`).
#[cold]
pub fn solve_open(
    stage: &mut Abstract,
    function: &crate::bytecode::Function,
    context: DecodeContext<'_>,
    (index, entry): (u32, AbstractFrame),
) -> Solved {
    let code: Vec<WideInstruction> = function.instructions().collect();
    solve_code(stage, function, &code, context, (index, entry), None)
}

/// The solve runs once per compilation, off the per-operation path (`#[cold]` here and on the
/// driver's other allocating steps).
///
/// Solves function `index` of `program` from the frame `entry` over the shared `stage`, its calls
/// realized against the program's `calls` (`abstract_calls::realize`).
#[cold]
pub(super) fn solve(
    (stage, calls): (&mut Abstract, &mut Calls),
    program: &ResidualProgram,
    context: DecodeContext<'_>,
    (index, entry): (u32, AbstractFrame),
) -> Solved {
    let function = program.function(index as usize);
    let code: Vec<WideInstruction> = function.instructions().collect();
    solve_code(
        stage,
        function,
        &code,
        context,
        (index, entry),
        Some((program, index, calls)),
    )
}

/// The solve of `function`'s `code` from `entry`, its calls realized against `program` where
/// given, else any word.
#[cold]
fn solve_code<'a>(
    stage: &'a mut Abstract,
    function: &crate::bytecode::Function,
    code: &'a [WideInstruction],
    context: DecodeContext<'a>,
    (index, entry): (u32, AbstractFrame),
    program: Option<(&'a ResidualProgram, u32, &'a mut Calls)>,
) -> Solved {
    let blocks = Blocks::of(&Successors::of_code(function), code.len());
    let entry = AbstractFrame {
        constants: constants(code, context),
        at: (index, 0),
        ..entry
    };
    let mut flow = Flow::new(code, context, blocks, stage, entry);
    if program.is_some() {
        flow.before = vec![None; code.len()];
    }
    flow.program = program;
    let entries = dataflow::solve(&mut flow);
    let mut speculated = flow.speculated;
    speculated.sort_unstable();
    speculated.dedup();
    Solved {
        entries,
        int32: flow.int32,
        before: flow.before,
        returned: flow.returned,
        speculated,
    }
}

/// Every constant operand of `code` the decode `context` types, so the rows read it as the frame
/// holds its constant table (`ArithFrame::constant_operand`).
#[cold]
fn constants(code: &[WideInstruction], context: DecodeContext<'_>) -> Constants {
    let operands = code
        .iter()
        .flat_map(|instruction| [instruction.operand_b(), instruction.operand_c()]);
    let pooled: Vec<usize> = operands
        .filter_map(|operand| operand.constant_index())
        .map(usize::from)
        .collect();
    let mut typed = vec![None; pooled.iter().max().map_or(0, |&last| last + 1)];
    for index in pooled {
        typed[index] = context.constant(index);
    }
    Constants(typed.into())
}

/// The dataflow problem of one function's blocks over the abstract frame.
struct Flow<'a> {
    code: &'a [WideInstruction],
    context: DecodeContext<'a>,
    blocks: Blocks,
    block_of: Vec<usize>,
    stage: RefCell<&'a mut Abstract>,
    entry: AbstractFrame,
    /// The blocks each block's last transfer sends to, and the frame it sends each.
    edges: Vec<Vec<usize>>,
    sent: Vec<Vec<AbstractFrame>>,
    returned: Slot,
    /// The int32 facts before each instruction at the block's last transfer, which at the
    /// fixpoint ran from the block's final entry.
    int32: Int32Facts,
    /// The frame before each instruction at the block's last transfer, kept for a closed solve alone
    /// (`Solved::before`).
    before: Vec<Option<AbstractFrame>>,
    /// The program, this function's index in it, and the calls the solve realizes.
    program: Option<(&'a ResidualProgram, u32, &'a mut Calls)>,
    /// The instructions whose rows took a Stable fact (`Solved::speculated`).
    speculated: Vec<u32>,
}

impl<'a> Flow<'a> {
    #[cold]
    fn new(
        code: &'a [WideInstruction],
        context: DecodeContext<'a>,
        blocks: Blocks,
        stage: &'a mut Abstract,
        entry: AbstractFrame,
    ) -> Self {
        let mut block_of = vec![0; code.len() + 1];
        for (block, range) in blocks.ranges.iter().enumerate() {
            block_of[range.clone()].fill(block);
        }
        let count = blocks.ranges.len();
        let int32 = Int32Facts::new(code.len(), entry.slots.len());
        Self {
            code,
            context,
            blocks,
            block_of,
            stage: RefCell::new(stage),
            entry,
            edges: vec![Vec::new(); count],
            sent: vec![Vec::new(); count],
            returned: Slot::UNSET,
            int32,
            before: Vec::new(),
            program: None,
            speculated: Vec::new(),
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
            self.int32.record(pc, frame);
            if let Some(before) = self.before.get_mut(pc) {
                *before = Some(frame.clone());
            }
            control = step(self.stage.get_mut(), frame, &self.code[pc..], self.context);
            self.literal_filled(frame, pc, end);
            // A row that took a Stable fact (`speculated`) is retired where it would miss; any other
            // row that may miss defines what the VM's general operation does there.
            let speculated = self.stage.get_mut().speculated();
            let missed = self.stage.get_mut().missed();
            if speculated {
                self.speculated.push(pc as u32);
            } else if missed {
                self.missed_int(frame, pc);
            }
            match (frame.called.take(), self.program.as_mut()) {
                (Some(site), Some((program, caller, calls))) => realize(
                    (self.stage.get_mut(), calls),
                    program,
                    (*caller, frame),
                    site,
                ),
                // An open world's callee is the rest of the program's: it returns any word.
                (Some(site), None) => {
                    frame.write(
                        self.stage.get_mut(),
                        site.result,
                        AbstractValue::TOP,
                        crate::typed_ir::Type::ANY,
                    );
                }
                (None, _) => {}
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
        let (mut edges, mut sent) = (Vec::new(), Vec::new());
        let mut push = |target: usize, frame: AbstractFrame| {
            edges.push(target);
            sent.push(frame);
        };
        match control {
            Some(AbstractControl::Branch(condition)) => {
                self.branch_edges(block, out, condition, &mut push)
            }
            Some(AbstractControl::Return(register)) => {
                let slot = out
                    .slots
                    .get(usize::from(register))
                    .copied()
                    .unwrap_or(Slot::ANY);
                self.returned = self.returned.join(self.stage.get_mut(), slot);
            }
            Some(AbstractControl::Raise(_)) => {}
            Some(AbstractControl::Table(entries)) => {
                self.table_edges(block, out, entries, &mut push)
            }
            _ => self.normal_edges(block, out, &mut push),
        }
        self.handler_edges(block, input, out, &mut push);
        self.edges[block] = edges;
        self.sent[block] = sent;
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
        let target = self.block_of[self.code[end - 1].jump_target() as usize];
        for (taken, edge, to) in [
            (AbstractCond::False, Edge::Following, self.block_of[end]),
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
                self.block_of[entry],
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
    let stepped = decoded((instruction, following), context)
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
/// is any word, and any cell where it writes the heap.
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
    if instruction.op().writes_heap() {
        stage.escape();
    }
}

/// The staged operation of `instruction`, as the interpreter's plan decodes it (`FunctionPlan`): a
/// literal and a proved name read under the abstract stage's proof, which holds nothing; any other
/// under `context`; an instruction no row decodes, the allocation it makes of the instructions
/// `following` it, where it makes one.
fn decoded(
    (instruction, following): (WideInstruction, &[WideInstruction]),
    context: DecodeContext<'_>,
) -> Option<Operation<AbstractValue, ()>> {
    let staged = match instruction.op().staged() {
        Some(Decoder::Literal) => Operation::decode_literal(instruction, ()),
        Some(Decoder::Proved) => Operation::decode_load_name(instruction, ()),
        _ => Operation::decode(instruction, context),
    };
    staged.or_else(|| {
        let (destination, allocation) = super::Allocation::decode(instruction, following)?;
        Some(Operation::Allocate {
            destination,
            allocation,
            proof: (),
        })
    })
}

impl Dataflow for Flow<'_> {
    type State = AbstractFrame;

    fn blocks(&self) -> usize {
        self.blocks.ranges.len()
    }
    fn edges(&self, block: usize) -> &[usize] {
        &self.edges[block]
    }
    fn entry_state(&self, block: usize) -> Option<AbstractFrame> {
        (block == 0).then(|| self.entry.clone())
    }
    fn join(&self, into: &mut AbstractFrame, incoming: &AbstractFrame) -> bool {
        into.join(&mut self.stage.borrow_mut(), incoming)
    }
    /// The join of the frames reaching a block along `from`'s `index`th edge. An edge running back
    /// (to a block at or before `from`) closes a cycle: once the join there has grown
    /// `WIDENING_ROUNDS` times, every word that grows again widens, so each cycle settles in
    /// finitely many rounds. A forward join only hulls, so a range a branch proved on each arm
    /// survives where the arms meet.
    fn join_edge_at(
        &self,
        from: usize,
        index: usize,
        _out: &AbstractFrame,
        into: &mut AbstractFrame,
    ) -> bool {
        let back = self.edges(from)[index] <= from;
        // Only a growth past `WIDENING_ROUNDS` widens, so only then is the frame before it kept.
        let widens = back && widens_at(into.rounds + 1);
        let before = widens.then(|| into.slots.clone());
        let grew = self.join(into, &self.sent[from][index]);
        if grew {
            into.rounds += 1;
            if let Some(before) = before {
                into.widen(&before);
            }
        }
        grew
    }
    fn transfer(&mut self, block: usize, state: &AbstractFrame) -> AbstractFrame {
        let mut frame = state.clone();
        let control = self.run(block, &mut frame);
        self.send(block, state, &frame, control);
        frame
    }
    fn transfer_edge_at(&self, block: usize, index: usize, _out: &AbstractFrame) -> AbstractFrame {
        self.sent[block][index].clone()
    }
}
