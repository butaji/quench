//! What a solve keeps per instruction: the worklist of instructions to transfer, and each one's register values,
//! which an instruction's successors receive from it.

use super::kinds::{Context, Val};
use super::trails::{self, LeTable};
use quench_runtime::bytecode::WideInstruction;
use std::borrow::Cow;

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
    (mut state, rels): (Vec<Val>, &LeTable),
) -> Result<(), String> {
    let targets = successors(pc, instruction);
    let last = targets.len().saturating_sub(1);
    for (edge, next) in targets.into_iter().enumerate() {
        let Some(narrowed) = super::heap::narrowed(cx, &state, (pc, instruction), next != pc + 1)
        else {
            continue;
        };
        // A branch the comparison's int32 ranges leave no value for is never taken: it carries no state to `next`.
        let Some(bounded) = super::ops::bounded(cx, &narrowed, (pc, instruction), next != pc + 1)
        else {
            continue;
        };
        let arriving = trails::narrowed(&bounded, rels);
        let previous = states.get(next).ok_or("a jump past the function")?;
        let table = heads.arriving(
            rels,
            &arriving,
            (pc, next),
            previous.as_ref().map(|_| &tables[next]),
        );
        let narrowing = owned(arriving)
            .or_else(|| owned(bounded))
            .or_else(|| owned(narrowed));
        let arriving = carried(narrowing, &mut state, edge == last);
        arrive(
            (&mut *work, &mut *states, &mut *tables),
            (pc, next),
            (arriving, table),
        );
    }
    Ok(())
}

/// The state an edge carries: its own narrowing, if one made it; else the state itself, which the last edge takes
/// whole.
fn carried(narrowing: Option<Vec<Val>>, state: &mut Vec<Val>, last: bool) -> Cow<'_, [Val]> {
    match narrowing {
        Some(narrowed) => Cow::Owned(narrowed),
        None if last => Cow::Owned(std::mem::take(state)),
        None => Cow::Borrowed(state.as_slice()),
    }
}

/// Joins `arriving`, the kinds an edge from `pc` carries with the relations `table`, into `next`'s, queueing `next`
/// where either changed.
fn arrive(
    (work, states, tables): (&mut Worklist, &mut [Option<Vec<Val>>], &mut [LeTable]),
    (pc, next): (usize, usize),
    (arriving, table): (Cow<'_, [Val]>, LeTable),
) {
    // Only a back edge widens (a loop's head); a forward one keeps the hull, so a comparison's narrowing holds.
    let combine: fn(&Val, &Val) -> Val = if next <= pc { Val::join } else { Val::hull };
    let changed = join_into(&mut states[next], arriving, combine);
    if changed || tables[next] != table {
        tables[next] = table;
        work.push(next);
    }
}

/// The instructions control reaches from `instruction` at `pc`.
fn successors(pc: usize, instruction: WideInstruction) -> Vec<usize> {
    let mut targets = Vec::new();
    quench_runtime::bytecode::for_each_instruction_successor(pc, instruction, |next| {
        targets.push(next)
    });
    targets
}

/// The state a narrowing built, or `None` where it kept the one it read.
fn owned(state: Cow<'_, [Val]>) -> Option<Vec<Val>> {
    match state {
        Cow::Owned(state) => Some(state),
        Cow::Borrowed(_) => None,
    }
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
    state: Cow<'_, [Val]>,
    combine: fn(&Val, &Val) -> Val,
) -> bool {
    let Some(old) = slot else {
        *slot = Some(state.into_owned());
        return true;
    };
    let mut changed = false;
    for (kept, incoming) in old.iter_mut().zip(state.iter()) {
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
