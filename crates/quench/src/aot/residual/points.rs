//! What a solve keeps per instruction: the worklist of instructions to transfer, and each one's register values,
//! which an instruction's successors receive from it.

use super::kinds::{Context, Val};
use super::state::State;
use super::trails::{self, LeTable};
use quench_runtime::bytecode::WideInstruction;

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
/// every successor whose kinds changed. Each successor shares the chunks it agrees on with `pc`'s kinds.
pub(super) fn propagate(
    cx: &Context<'_>,
    (work, states, tables, heads): Points<'_>,
    (pc, instruction): (usize, WideInstruction),
    (state, rels): (&[Val], &LeTable),
) -> Result<(), String> {
    let source = states[pc].clone();
    for next in successors(pc, instruction) {
        let Some(narrowed) = super::heap::narrowed(cx, state, (pc, instruction), next != pc + 1)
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
        arrive(
            (&mut *work, &mut *states, &mut *tables),
            (pc, next),
            ((&arriving, source.as_ref()), table),
        );
    }
    Ok(())
}

/// Joins `arriving`, the kinds an edge from `pc` carries with the relations `table`, into `next`'s, queueing `next`
/// where either changed.
fn arrive(
    (work, states, tables): (&mut Worklist, &mut [Option<State>], &mut [LeTable]),
    (pc, next): (usize, usize),
    (arriving, table): ((&[Val], Option<&State>), LeTable),
) {
    // Only a back edge widens (a loop's head); a forward one keeps the hull, so a comparison's narrowing holds.
    let combine: fn(&Val, &Val) -> Val = if next <= pc { Val::join } else { Val::hull };
    let changed = join_into(&mut states[next], arriving, combine);
    if changed || tables[next] != table {
        tables[next] = table;
        work.push(next);
    }
}

/// Joins `caught`, the kinds a throw at `pc` carries, into the handler at `target`, queueing it where they
/// changed.
pub(super) fn catch(
    (work, states, tables): (&mut Worklist, &mut [Option<State>], &mut [LeTable]),
    (pc, target): (usize, usize),
    caught: &[Val],
) -> Result<(), String> {
    let source = states[pc].clone();
    let slot = states
        .get_mut(target)
        .ok_or("a handler past the function")?;
    // A handler is entered from any point its range raises at, so it holds no relation.
    if join_into(slot, (caught, source.as_ref()), Val::join) || !tables[target].is_empty() {
        tables[target] = LeTable::default();
        work.push(target);
    }
    Ok(())
}

/// The instructions control reaches from `instruction` at `pc`.
fn successors(pc: usize, instruction: WideInstruction) -> Vec<usize> {
    let mut targets = Vec::new();
    quench_runtime::bytecode::for_each_instruction_successor(pc, instruction, |next| {
        targets.push(next)
    });
    targets
}

/// What a solve keeps per point: the worklist, each pc's register values and relations, and the loop heads.
pub(super) type Points<'a> = (
    &'a mut Worklist,
    &'a mut [Option<State>],
    &'a mut [LeTable],
    &'a trails::Heads,
);

/// Joins `state` into the values a point holds (`slot`), each register by `combine` (`Val::join` widens a back
/// edge, `Val::hull` keeps a forward one). An empty point takes `state`, sharing the chunks it agrees on with
/// `source`, the state of the point the edge leaves. Returns whether the point changed.
fn join_into(
    slot: &mut Option<State>,
    (state, source): (&[Val], Option<&State>),
    combine: fn(&Val, &Val) -> Val,
) -> bool {
    match slot {
        Some(old) => old.join(state, combine),
        None => {
            *slot = Some(State::sharing(state, source));
            true
        }
    }
}
