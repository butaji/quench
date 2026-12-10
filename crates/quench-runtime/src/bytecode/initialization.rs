//! Definite initialization of lexical local slots. `InitializeTdz` opens a slot's temporal
//! dead zone and an initializing store closes it; a slot whose every read is reached only
//! with its dead zone closed, on every path and every handler edge, observes no TDZ and can
//! be read and written as a plain frame local.

use crate::bitset::BitSet;

use super::{
    ControlEdge, Function, ImmediateRole, InstructionField, Operand, OperandKind, Superinstruction,
    Traits, WideInstruction,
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

impl Function {
    /// The definite-initialization edge fact of this function's local slots (`Initialized`): a slot no
    /// `InitializeTdz` names starts initialized (`undefined`) and stays so; a slot one names is initialized
    /// where no read can reach it while maybe-uninitialized (`initialized_before_reads`).
    pub fn initialized_locals(&self, superinstructions: &[Superinstruction]) -> Initialized {
        let mut dead_zone = BitSet::new(usize::from(self.locals));
        for instruction in self.instructions_of(|op| op.traits().has(Traits::TDZ_INITIALIZE)) {
            dead_zone.insert(instruction.local_slot());
        }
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
    let mut proven = candidates.clone();
    let dense = dense_indices(candidates);
    let count = dense.iter().flatten().count();
    if count == 0 {
        return proven;
    }
    let words = count.div_ceil(u64::BITS as usize);
    let decoded: Vec<WideInstruction> = function.instructions().collect();
    let blocks = flow.get_or_init(|| BasicBlocks::of(function, &decoded));
    // States are kept per basic block, not per instruction: a row per instruction grows with
    // code length times candidates (lucide-react's 1.2 MB bundle: tens of MiB, TOD-140).
    let mut maybe_uninitialized = crate::bitset::BitRows::new(blocks.count, count);
    maybe_uninitialized.join(0, &entry_bits(&dense, uninitialized_at_entry, words));
    let inputs = SweepInputs {
        decoded: &decoded,
        blocks,
        dense: &dense,
        superinstructions,
        uninitialized_at_entry,
    };
    sweep_to_fixpoint(&inputs, &mut maybe_uninitialized, &mut proven, words);
    proven
}

/// Sweeps every block of `inputs` until a sweep changes no block's states.
fn sweep_to_fixpoint(
    inputs: &SweepInputs<'_>,
    maybe_uninitialized: &mut crate::bitset::BitRows,
    proven: &mut BitSet,
    words: usize,
) {
    let mut state = vec![0; words];
    let mut abrupt = vec![0; words];
    let mut changed = true;
    while changed {
        changed = false;
        for (block, &start) in inputs.blocks.starts.iter().enumerate() {
            changed |= sweep_block(
                inputs,
                block,
                start,
                maybe_uninitialized,
                proven,
                &mut state,
                &mut abrupt,
            );
        }
    }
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

/// One pass over the block at `(block, start)`: its instructions' accesses to the states, and
/// the candidates they prove read-initialized. Returns whether a block gained uninitialized
/// bits that a later sweep must propagate.
fn sweep_block(
    inputs: &SweepInputs,
    block: usize,
    start: usize,
    maybe_uninitialized: &mut crate::bitset::BitRows,
    proven: &mut BitSet,
    state: &mut [u64],
    abrupt: &mut [u64],
) -> bool {
    let blocks = inputs.blocks;
    let mut changed = false;
    state.copy_from_slice(maybe_uninitialized.row(block));
    let mut pc = start;
    while let Some(&instruction) = inputs.decoded.get(pc) {
        apply_instruction(inputs, pc, instruction, proven, state, abrupt);
        let mut falls_through = false;
        blocks.successors.at(pc).for_each(|(successor, edge)| {
            if blocks.continues(pc, successor, edge) {
                falls_through = true;
                return;
            }
            let incoming = match edge {
                ControlEdge::Normal => &*state,
                ControlEdge::Handler => &*abrupt,
            };
            // A later block takes its gain in this sweep; only a loop asks for another.
            if let Some(target) = blocks.at(successor) {
                changed |= maybe_uninitialized.join(target, incoming) & (target <= block);
            }
        });
        if !falls_through {
            break;
        }
        pc += 1;
    }
    changed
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
    /// The first pc of each block, ascending; the entry is block 0.
    starts: Vec<usize>,
    /// The block starting at each pc, with one entry past the end for the function's end.
    block_at: Vec<Option<u32>>,
    count: usize,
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
        let count = starts.len();
        // The function's end is a join point no instruction follows.
        starts.retain(|&pc| pc < end);
        Self {
            starts,
            block_at,
            count,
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
            if operand.kind() == Some(OperandKind::Local) {
                access(usize::from(operand.payload()), Access::Read);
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
