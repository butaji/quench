//! The worklist of points a solve transfers, and the join of a point's state into its successors (`propagate`), with each
//! point's relations and loop heads.
use super::*;
use crate::aot::residual::{heap, ops, trails};

/// The instructions waiting to be transferred: a stack, and a bitset with one bit per pc that
/// is set while the pc is on the stack.
pub(super) struct Worklist {
    pending: Vec<usize>,
    queued: Vec<u64>,
}

impl Worklist {
    /// A worklist for `len` instructions that starts with the entry, instruction 0.
    pub(super) fn starting(len: usize) -> Self {
        Self {
            pending: vec![0],
            queued: vec![0; len.div_ceil(BITS)],
        }
    }

    /// Queues `pc` unless it already waits.
    pub(super) fn push(&mut self, pc: usize) {
        let (word, mask) = bit(pc);
        if self.queued[word] & mask == 0 {
            self.queued[word] |= mask;
            self.pending.push(pc);
        }
    }

    /// The instruction to transfer next, now no longer queued.
    pub(super) fn pop(&mut self) -> Option<usize> {
        let pc = self.pending.pop()?;
        let (word, mask) = bit(pc);
        self.queued[word] &= !mask;
        Some(pc)
    }
}

/// The bits of a queued-pc word.
const BITS: usize = u64::BITS as usize;

/// The word and mask of `pc`'s bit in a worklist's bitset.
fn bit(pc: usize) -> (usize, u64) {
    (pc / BITS, 1 << (pc % BITS))
}

/// Joins `state`, the kinds after the instruction at `pc`, into each successor's kinds, queueing
/// every successor whose kinds changed.
pub(super) fn propagate(
    cx: &Context<'_>,
    (work, states, tables, heads): Points<'_>,
    (pc, instruction): (usize, WideInstruction),
    (state, rels): (&[Val], &LeTable),
) -> Result<(), String> {
    let mut targets = smallvec::SmallVec::<[usize; 2]>::new();
    quench_runtime::bytecode::for_each_instruction_successor(pc, instruction, |next| {
        targets.push(next)
    });
    for next in targets {
        let jumps = next != pc + 1;
        let Some(narrowed) = heap::narrowed(cx, state, (pc, instruction), jumps) else {
            continue;
        };
        // A branch the comparison's int32 ranges leave no value for is never taken: it carries no state to `next`.
        let Some(bounded) = ops::bounded(cx, &narrowed, (pc, instruction), jumps) else {
            continue;
        };
        let state = &*trails::narrowed(&bounded, rels);
        join_successor((work, states, tables, heads), (pc, next), rels, state)?;
    }
    Ok(())
}

/// Joins the state a jump from `pc` carries into the point `next`, and the relations it arrives with, queueing the point if
/// either changed. Only a back edge widens (a loop's head); a forward one keeps the hull, so a comparison's narrowing holds.
fn join_successor(
    (work, states, tables, heads): Points<'_>,
    (pc, next): (usize, usize),
    rels: &LeTable,
    state: &[Val],
) -> Result<(), String> {
    let combine: fn(&Val, &Val) -> Val = if next <= pc { Val::join } else { Val::hull };
    let previous = states.get(next).ok_or("a jump past the function")?;
    let table = heads.arriving(
        rels,
        state,
        (pc, next),
        previous.as_ref().map(|_| &tables[next]),
    );
    if join_into(&mut states[next], state, combine) | table.is_some() {
        work.push(next);
    }
    if let Some(table) = table {
        tables[next] = table;
    }
    Ok(())
}

/// What a solve keeps per point: the worklist, each pc's register values and relations, and the loop heads.
pub(super) type Points<'a> = (
    &'a mut Worklist,
    &'a mut [Option<Vec<Val>>],
    &'a mut [LeTable],
    &'a trails::Heads,
);

/// Joins `state` into the values a point holds (`slot`) in place, each register by `combine` (`Val::join` widens a
/// back edge, `Val::hull` keeps a forward one). An empty point takes `state`. Returns whether the point changed.
pub(super) fn join_into(
    slot: &mut Option<Vec<Val>>,
    state: &[Val],
    combine: fn(&Val, &Val) -> Val,
) -> bool {
    let Some(old) = slot else {
        *slot = Some(state.to_vec());
        return true;
    };
    let mut changed = false;
    for (kept, incoming) in old.iter_mut().zip(state) {
        // Both joins are idempotent: a register that arrives as it is kept stays.
        if kept == incoming {
            continue;
        }
        let joined = combine(kept, incoming);
        if joined != *kept {
            *kept = joined;
            changed = true;
        }
    }
    changed
}
