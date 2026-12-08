//! The join form of the distant producer rule: a `Move` that arms of a branch reach, each ending
//! in a producer of its source (`d = c ? a : b`). Each arm's producer writes the destination
//! instead, and the move goes.

use super::*;

/// What a join's arms are found by, derived once per pass when a `Move` is a jump target: each
/// pc's predecessors (`CodeLiveness::successors` reversed) and the region boundaries, which no
/// arm crosses.
pub(super) struct JoinFacts {
    predecessors: Predecessors,
    boundaries: crate::bitset::BitSet,
}

impl JoinFacts {
    pub(super) fn of(function: &BcFunction, analysis: &CodeLiveness) -> Self {
        let length = function.code.len();
        let mut table = vec![smallvec::SmallVec::new(); length + 1];
        for pc in 0..length {
            for (target, _) in analysis.successors.at(pc) {
                table[target].push(pc as u32);
            }
        }
        Self {
            predecessors: Predecessors(table),
            boundaries: region_boundaries(
                length,
                &function.handlers,
                function.parameter_end_pc,
                &function.binding_sites,
            ),
        }
    }

    pub(super) fn parts(&self) -> (&Predecessors, &crate::bitset::BitSet) {
        (&self.predecessors, &self.boundaries)
    }
}

/// The predecessors of each pc.
pub(super) struct Predecessors(Vec<smallvec::SmallVec<[u32; 2]>>);

/// An arm of a join: its producer and the lone unconditional jump that carries it to the move,
/// where it does not fall into it.
#[derive(Clone, Copy)]
struct Arm {
    producer: usize,
    jump: Option<usize>,
}

/// Retargets the producers of the arms that join at the `Move` at `target` to its destination
/// and drops the move. Only jumps lie between each producer and the move, so the destination is
/// written last on every path, as the move wrote it: nothing between reads or writes either
/// register, and no handler is entered there. The source is dead after the move. The live sets
/// change only on the jumps and the move: the source is no longer live there, and the
/// destination is, where it is live after the move; each producer's own live set is unchanged.
/// Returns the pcs whose transfers changed.
pub(super) fn coalesce_join(
    function: &mut BcFunction,
    analysis: &mut CodeLiveness,
    (predecessors, boundaries): (&Predecessors, &crate::bitset::BitSet),
    storage: RegisterSet,
    target: usize,
) -> Option<smallvec::SmallVec<[usize; 3]>> {
    let mov = function.code[target];
    let (source, destination) = (mov.register_b(), mov.result_register());
    let arms = join_arms(
        function,
        analysis,
        (predecessors, boundaries),
        storage,
        target,
    )?;
    let destination_out = register_bit(destination) & analysis.live[target + 1];
    for pc in arms.iter().filter_map(|arm| arm.jump).chain([target]) {
        let live = &mut analysis.live[pc];
        *live = (*live & !register_bit(source)) | destination_out;
    }
    for arm in &arms {
        function.code[arm.producer].set_result_register(destination);
    }
    function.code[target] = Instr::new(NOP, 0, 0, 0, 0);
    Some(
        arms.iter()
            .map(|arm| arm.producer)
            .chain([target])
            .collect(),
    )
}

/// The arms that join at the `Move` at `target`, where each may write its destination: the move
/// is no region boundary, copies a pair of plain registers and leaves its source dead, and each
/// predecessor is an arm (`arm_into`) whose producer is `retargetable`.
fn join_arms(
    function: &BcFunction,
    analysis: &CodeLiveness,
    (predecessors, boundaries): (&Predecessors, &crate::bitset::BitSet),
    storage: RegisterSet,
    target: usize,
) -> Option<smallvec::SmallVec<[Arm; 2]>> {
    let mov = function.code[target];
    let source = mov.register_b();
    let pair = register_bit(source) | register_bit(mov.result_register());
    if boundaries.contains(target)
        || pair.count_ones() != MOVE_REGISTERS
        || pair & storage != 0
        || liveness::live_out(&analysis.successors, &analysis.live, target) & register_bit(source)
            != 0
    {
        return None;
    }
    let arms = predecessors.0[target]
        .iter()
        .map(|&pc| arm_into(function, (predecessors, boundaries), pc as usize, target))
        .collect::<Option<smallvec::SmallVec<[Arm; 2]>>>()?;
    let retargetable = |arm: &Arm| retargetable(function, analysis, arm.producer, source, pair);
    (!arms.is_empty() && arms.iter().all(retargetable)).then_some(arms)
}

/// The arm whose predecessor `pc` reaches the move at `target`: a producer that falls into it,
/// or an unconditional jump that only its producer falls into.
fn arm_into(
    function: &BcFunction,
    (predecessors, boundaries): (&Predecessors, &crate::bitset::BitSet),
    pc: usize,
    target: usize,
) -> Option<Arm> {
    let instruction = function.code[pc];
    if pc + 1 == target && instruction.op() != JUMP {
        return Some(Arm {
            producer: pc,
            jump: None,
        });
    }
    let producer = pc.checked_sub(1)?;
    (instruction.op() == JUMP
        && !instruction.is_wide()
        && !boundaries.contains(pc)
        && predecessors.0[pc].as_slice() == [producer as u32])
    .then_some(Arm {
        producer,
        jump: Some(pc),
    })
}

/// Whether the instruction at `producer` may write the move's destination in place of `source`:
/// a narrow producer that coalesces at a distance, writes only `source`, reads neither register,
/// and whose handlers read neither.
fn retargetable(
    function: &BcFunction,
    analysis: &CodeLiveness,
    producer: usize,
    source: Register,
    pair: RegisterSet,
) -> bool {
    let instruction = function.code[producer];
    let (read, written) = analysis.transfers[producer];
    !instruction.is_wide()
        && coalesces_at_a_distance(instruction.op())
        && instruction.result_register() == source
        && written == register_bit(source)
        && read & pair == 0
        && analysis.handler_live(producer) & pair == 0
}
