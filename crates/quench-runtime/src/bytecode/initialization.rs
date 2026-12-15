//! Definite initialization of lexical local slots. `InitializeTdz` opens a slot's temporal
//! dead zone and an initializing store closes it; a slot whose every read is reached only
//! with its dead zone closed, on every path and every handler edge, observes no TDZ and can
//! be read and written as a plain frame local.

use crate::bitset::BitSet;

use super::control_flow::{Algebra, fold};
use super::{
    ControlEdge, Function, ImmediateRole, InstructionField, Operand, Superinstruction, Traits,
    WideInstruction,
};

/// How one instruction member touches a local slot.
#[derive(Clone, Copy)]
enum Access {
    /// Opens the dead zone (`InitializeTdz`).
    Uninitialize,
    /// An initializing store, or a numeric local target formed only from one.
    Initialize,
    /// A read, or a store that checks the binding is initialized first.
    Read,
    /// A slot access this analysis does not model; the slot keeps its general path.
    Opaque,
}

/// The edge fact of definite initialization over one function: the local slots whose binding no read
/// reaches inside its temporal dead zone, on any path. Only `Function::initialized_locals` makes one,
/// from the function's own flow, so a tier that holds it trusts it and re-tests nothing at run time: a
/// checked local row on such a slot is its plain row (`staged::Operation::initialized`).
#[derive(Clone, Debug)]
pub struct Initialized(BitSet);

impl Initialized {
    /// The fact for slot `slot`, where its binding is initialized before every read of it.
    pub fn slot(&self, slot: u16) -> Option<InitializedSlot> {
        self.0
            .contains(usize::from(slot))
            .then_some(InitializedSlot(slot))
    }
}

/// One slot of an `Initialized` fact: only `Initialized::slot` makes one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InitializedSlot(u16);

impl InitializedSlot {
    /// The slot whose binding is initialized before every read.
    pub fn index(self) -> u16 {
        self.0
    }
}

/// The frame slots a plain store writes, the candidates `written_frame_slots` proves initialized.
struct PlainFrameStores<'a> {
    function: &'a Function,
    program: &'a super::ResidualProgram,
    candidates: BitSet,
}

impl Algebra for PlainFrameStores<'_> {
    type Out = BitSet;

    fn instr(&mut self, _pc: usize, instruction: WideInstruction) {
        if !instruction.op().traits().has(Traits::FRAME_LOCAL_STORE) {
            return;
        }
        let slot = instruction.local_slot();
        if self.function.plain_local(self.program, slot)
            && !self.function.local_slot_uses_environment(slot)
        {
            self.candidates.insert(slot);
        }
    }

    fn finish(self) -> BitSet {
        self.candidates
    }
}

/// The slots a `InitializeTdz` opens, the dead zone `initialized_locals` starts from.
struct DeadZoneSlots(BitSet);

impl Algebra for DeadZoneSlots {
    type Out = BitSet;

    fn instr(&mut self, _pc: usize, instruction: WideInstruction) {
        if instruction.op().traits().has(Traits::TDZ_INITIALIZE) {
            self.0.insert(instruction.local_slot());
        }
    }

    fn finish(self) -> BitSet {
        self.0
    }
}

impl Function {
    /// Frame slots that can start without a value in SSA. The same analysis
    /// used for register promotion must prove a store before every read,
    /// including reads fused into a field access or a handler.
    pub fn written_frame_slots(&self, program: &super::ResidualProgram) -> Initialized {
        let candidates = fold(
            self,
            PlainFrameStores {
                function: self,
                program,
                candidates: BitSet::new(usize::from(self.locals)),
            },
        );
        Initialized(initialized_before_reads(
            self,
            &program.superinstructions,
            &candidates,
            &candidates,
            &FlowCell::new(),
        ))
    }

    /// The definite-initialization edge fact of this function's local slots (`Initialized`): a slot no
    /// `InitializeTdz` names starts initialized (`undefined`) and stays so; a slot one names is initialized
    /// where no read can reach it while maybe-uninitialized (`initialized_before_reads`).
    pub fn initialized_locals(&self, superinstructions: &[Superinstruction]) -> Initialized {
        let dead_zone = fold(self, DeadZoneSlots(BitSet::new(usize::from(self.locals))));
        let initialized = initialized_before_reads(
            self,
            superinstructions,
            &dead_zone,
            &BitSet::default(),
            &FlowCell::new(),
        );
        Initialized(BitSet::from_fn(usize::from(self.locals), |slot| {
            !dead_zone.contains(slot) || initialized.contains(slot)
        }))
    }
}

/// The basic blocks of a function's control flow, built on the first analysis that needs them
/// and shared by every later one over the same flow: a pass that renames operations without
/// moving control (plain local specialization) keeps them.
pub(crate) type FlowCell = std::cell::OnceCell<BasicBlocks>;

/// Of `candidates`, the slots that no read can reach while maybe-uninitialized. Function
/// entry leaves a slot initialized unless `uninitialized_at_entry` names it, as for a
/// register that replaces a slot and starts with whatever its pooled frame held; after that
/// only `InitializeTdz` makes a slot maybe-uninitialized.
/// The blocks in `flow`, when set, are those of `function`'s current control flow.
pub(crate) fn initialized_before_reads(
    function: &Function,
    superinstructions: &[Superinstruction],
    candidates: &BitSet,
    uninitialized_at_entry: &BitSet,
    flow: &FlowCell,
) -> BitSet {
    let proven = candidates.clone();
    let dense = dense_indices(candidates);
    let count = dense.iter().flatten().count();
    if count == 0 {
        return proven;
    }
    let words = count.div_ceil(u64::BITS as usize);
    let decoded: Vec<WideInstruction> = function.instructions().collect();
    let blocks = flow.get_or_init(|| BasicBlocks::of(function, &decoded));
    let mut problem = Definite {
        inputs: SweepInputs {
            decoded: &decoded,
            blocks,
            dense: &dense,
            superinstructions,
            uninitialized_at_entry,
        },
        entry: entry_bits(&dense, uninitialized_at_entry, words),
        proven,
        abrupt: Vec::new(),
        exits: vec![Exits::default(); blocks.starts.len()],
    };
    // States are kept per basic block, not per instruction: a row per instruction grows with
    // code length times candidates (lucide-react's 1.2 MB bundle: tens of MiB, TOD-140).
    crate::dataflow::solve(&mut problem);
    problem.proven
}

/// Definite initialization as a forward problem over the basic blocks (`initialized_before_reads`).
struct Definite<'a> {
    inputs: SweepInputs<'a>,
    entry: Vec<u64>,
    proven: BitSet,
    abrupt: Vec<u64>,
    exits: Vec<Exits>,
}

/// What one block's walk sends along its edges, in the order the walk takes them: each edge's
/// target, and for an edge whose state is not the block's output, the offset of that state in
/// `snapshots`.
#[derive(Clone, Default)]
struct Exits {
    targets: Vec<usize>,
    carried: Vec<Option<usize>>,
    snapshots: Vec<u64>,
}

impl crate::dataflow::Dataflow for Definite<'_> {
    type State = Vec<u64>;

    fn blocks(&self) -> usize {
        self.exits.len()
    }

    fn edges(&self, block: usize) -> &[usize] {
        &self.exits[block].targets
    }

    fn entry_state(&self, block: usize) -> Option<Vec<u64>> {
        Some(if block == 0 {
            self.entry.clone()
        } else {
            vec![0; self.entry.len()]
        })
    }

    fn join(&self, into: &mut Vec<u64>, incoming: &Vec<u64>) -> bool {
        join_words(into, incoming)
    }

    fn transfer(&mut self, block: usize, state: &Vec<u64>) -> Vec<u64> {
        sweep_block(
            &self.inputs,
            block,
            state,
            &mut self.proven,
            &mut self.abrupt,
            &mut self.exits[block],
        )
    }

    fn transfer_edge_at(&self, block: usize, index: usize, out: &Vec<u64>) -> Vec<u64> {
        let exits = &self.exits[block];
        match exits.carried[index] {
            None => out.clone(),
            Some(offset) => exits.snapshots[offset..offset + out.len()].to_vec(),
        }
    }

    fn join_edge_at(
        &self,
        block: usize,
        index: usize,
        out: &Vec<u64>,
        into: &mut Vec<u64>,
    ) -> bool {
        let exits = &self.exits[block];
        match exits.carried[index] {
            None => join_words(into, out),
            Some(offset) => join_words(into, &exits.snapshots[offset..offset + out.len()]),
        }
    }
}

/// Joins the bits of `incoming` into `into`; true when `into` changed.
fn join_words(into: &mut [u64], incoming: &[u64]) -> bool {
    let mut grew = false;
    for (word, &bits) in into.iter_mut().zip(incoming) {
        let next = *word | bits;
        grew |= next != *word;
        *word = next;
    }
    grew
}

/// The read-only facts of one sweep over a function's blocks.
struct SweepInputs<'a> {
    decoded: &'a [WideInstruction],
    blocks: &'a BasicBlocks,
    dense: &'a [Option<usize>],
    superinstructions: &'a [Superinstruction],
    uninitialized_at_entry: &'a BitSet,
}

/// The candidates uninitialized on entry, as bits over their dense indices.
fn entry_bits(dense: &[Option<usize>], uninitialized_at_entry: &BitSet, words: usize) -> Vec<u64> {
    let mut entry = vec![0; words];
    let entering = dense
        .iter()
        .enumerate()
        .filter(|(slot, _)| uninitialized_at_entry.contains(*slot));
    for index in entering.filter_map(|(_, index)| *index) {
        entry[index / u64::BITS as usize] |= 1 << (index % u64::BITS as usize);
    }
    entry
}

/// One walk of the block `block` from `state`: its instructions' accesses to the states, and the
/// candidates they prove read-initialized. Records each edge the walk takes into `exits`, with a
/// snapshot of the state it carries unless that is the block's output: a handler edge's abrupt
/// state, or a normal edge taken while the walk goes on. Returns the state at the block's end.
fn sweep_block(
    inputs: &SweepInputs,
    block: usize,
    state: &[u64],
    proven: &mut BitSet,
    abrupt: &mut Vec<u64>,
    exits: &mut Exits,
) -> Vec<u64> {
    let blocks = inputs.blocks;
    exits.targets.clear();
    exits.carried.clear();
    exits.snapshots.clear();
    let mut state = state.to_vec();
    abrupt.clear();
    abrupt.resize(state.len(), 0);
    let mut pc = blocks.starts[block];
    while let Some(&instruction) = inputs.decoded.get(pc) {
        apply_instruction(inputs, pc, instruction, proven, &mut state, abrupt);
        let falls_through = record_exits(blocks, pc, (&state, abrupt), exits);
        if !falls_through {
            break;
        }
        pc += 1;
    }
    state
}

/// Records into `exits` each edge leaving `pc` for another block, with a snapshot of the state
/// it carries (the abrupt state on a handler edge, the normal one while the walk goes on);
/// whether `pc` falls through to the next instruction.
fn record_exits(
    blocks: &BasicBlocks,
    pc: usize,
    (state, abrupt): (&[u64], &[u64]),
    exits: &mut Exits,
) -> bool {
    let falls_through = blocks
        .successors
        .at(pc)
        .any(|(successor, edge)| blocks.continues(pc, successor, edge));
    for (successor, edge) in blocks.successors.at(pc) {
        if blocks.continues(pc, successor, edge) {
            continue;
        }
        let Some(target) = blocks.at(successor) else {
            continue;
        };
        let carried = if falls_through || edge == ControlEdge::Handler {
            let offset = exits.snapshots.len();
            let incoming = if edge == ControlEdge::Handler {
                abrupt
            } else {
                state
            };
            exits.snapshots.extend_from_slice(incoming);
            Some(offset)
        } else {
            None
        };
        exits.targets.push(target);
        exits.carried.push(carried);
    }
    falls_through
}

/// Applies the instruction at `pc` to the states: an abrupt exit takes the state it leaves,
/// then each slot access of the instruction, or of each member of a superinstruction.
fn apply_instruction(
    inputs: &SweepInputs,
    pc: usize,
    instruction: WideInstruction,
    proven: &mut BitSet,
    state: &mut [u64],
    abrupt: &mut [u64],
) {
    if inputs.blocks.interruptible(pc) {
        abrupt.copy_from_slice(state);
    }
    let uninitialized_at_entry = inputs.uninitialized_at_entry;
    match instruction.op().immediate_role() {
        ImmediateRole::SuperinstructionIndex => {
            for member in inputs.superinstructions[instruction.superinstruction_index()].wide {
                accesses(member, uninitialized_at_entry, |slot, access| {
                    apply_access(inputs.dense, slot, access, proven, state, abrupt)
                });
            }
        }
        _ => accesses(instruction, uninitialized_at_entry, |slot, access| {
            apply_access(inputs.dense, slot, access, proven, state, abrupt)
        }),
    }
}

/// Applies one access to candidate `slot`: an uninitialize opens its dead zone, an initialize
/// closes it, and a read of an open one, or any opaque access, unproves the candidate. The
/// abrupt state takes what the access leaves open.
fn apply_access(
    dense: &[Option<usize>],
    slot: usize,
    access: Access,
    proven: &mut BitSet,
    state: &mut [u64],
    abrupt: &mut [u64],
) {
    let Some(Some(index)) = dense.get(slot).copied() else {
        return;
    };
    let (word, bit) = (
        index / u64::BITS as usize,
        1 << (index % u64::BITS as usize),
    );
    match access {
        Access::Uninitialize => state[word] |= bit,
        Access::Initialize => state[word] &= !bit,
        Access::Read if state[word] & bit != 0 => proven.remove(slot),
        Access::Read => {}
        Access::Opaque => proven.remove(slot),
    }
    abrupt[word] |= state[word];
}

/// Each candidate slot's index among the candidates.
fn dense_indices(candidates: &BitSet) -> Vec<Option<usize>> {
    let mut next = 0;
    (0..candidates.len())
        .map(|slot| {
            candidates.contains(slot).then(|| {
                next += 1;
                next - 1
            })
        })
        .collect()
}

/// The basic blocks of a function's decoded code. A block starts at the entry, at every
/// successor other than an instruction's own sole fall-through, and after every instruction
/// that does not only fall through, so control enters a block only at its start and the
/// states inside it are the forward walk from there.
pub(crate) struct BasicBlocks {
    /// The first pc of each block, ascending; the entry is block 0. The function's end, a join point
    /// no instruction follows, is the last block, with no instruction to walk.
    starts: Vec<usize>,
    /// The block starting at each pc, with one entry past the end for the function's end.
    block_at: Vec<Option<u32>>,
    /// Every pc's successors, listed once for all the passes over the blocks.
    successors: super::Successors,
}

impl BasicBlocks {
    fn of(function: &Function, decoded: &[WideInstruction]) -> Self {
        let successors = super::Successors::of(function, decoded);
        let end = decoded.len();
        let leader = successors.leaders(end);
        let mut starts = Vec::new();
        let mut block_at = vec![None; end + 1];
        for pc in leader.iter() {
            block_at[pc] = Some(starts.len() as u32);
            starts.push(pc);
        }
        Self {
            starts,
            block_at,
            successors,
        }
    }

    fn at(&self, pc: usize) -> Option<usize> {
        self.block_at
            .get(pc)
            .copied()
            .flatten()
            .map(|block| block as usize)
    }

    /// Whether a handler can interrupt the instruction at `pc`: only then are the states it
    /// passes through (`abrupt`) read, so only then are they gathered.
    fn interruptible(&self, pc: usize) -> bool {
        self.successors
            .at(pc)
            .any(|(_, edge)| edge == ControlEdge::Handler)
    }

    /// Whether control from `pc` to `successor` stays inside `pc`'s block.
    fn continues(&self, pc: usize, successor: usize, edge: ControlEdge) -> bool {
        successor == pc + 1 && edge == ControlEdge::Normal && self.at(successor).is_none()
    }
}

/// The local slots `instruction` touches, in execution order.
fn accesses(
    instruction: WideInstruction,
    uninitialized_at_entry: &BitSet,
    mut access: impl FnMut(usize, Access),
) {
    for &field in InstructionField::ALL {
        if instruction.op().field_layout(field).holds_operand() {
            let operand = Operand(instruction.field_value(field));
            if let Some(slot) = operand.local_index() {
                access(usize::from(slot), Access::Read);
            }
        }
    }
    // A field read fused onto a local (`rewrite::LocalField`) reads that local first.
    if let Some(local) = instruction.local_field_base() {
        access(usize::from(local), Access::Read);
    }
    if instruction.op().immediate_role() == ImmediateRole::LocalSlot {
        local_slot_access(instruction, uninitialized_at_entry, &mut access);
    }
    if let Some(target) = instruction.numeric_local_target() {
        access(usize::from(target), Access::Initialize);
    }
}

/// The access an instruction makes to the local slot in its immediate.
fn local_slot_access(
    instruction: WideInstruction,
    uninitialized_at_entry: &BitSet,
    access: &mut impl FnMut(usize, Access),
) {
    let slot = instruction.local_slot();
    let op = instruction.op();
    if op.traits().has(Traits::TDZ_INITIALIZE) {
        access(slot, Access::Uninitialize);
    } else if op.traits().has(Traits::FRAME_LOCAL_LOAD) {
        access(slot, Access::Read);
    // For a slot uninitialized at entry the question is only whether a value was
    // written: a plain slot's assigning store never meets a dead zone
    // (`plain_local_slots`).
    } else if op.traits().has(Traits::PLAIN_LOCAL_STORE) && uninitialized_at_entry.contains(slot) {
        access(slot, Access::Initialize);
    } else if op.traits().has(Traits::FRAME_LOCAL_STORE) {
        access(
            slot,
            if instruction.boolean_field(InstructionField::C) == Some(true) {
                Access::Initialize
            } else {
                Access::Read
            },
        );
    } else {
        access(slot, Access::Opaque);
    }
}
