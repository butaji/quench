//! The per-function fixpoint: the worklist over each pc's state and the propagation of its edges.
use super::*;

pub(in crate::aot::residual) struct Context<'a> {
    pub(in crate::aot::residual) program: &'a ResidualProgram,
    pub(in crate::aot::residual) bodies: &'a crate::aot::residual::bodies::Bodies,
    pub(in crate::aot::residual) functions: &'a [Option<FunctionKinds>],
    pub(in crate::aot::residual) registers: usize,
    /// The function the instruction is in, and its `this`.
    pub(in crate::aot::residual) function: u32,
    pub(in crate::aot::residual) this: &'a Val,
    /// The heap's facts as the last round left them.
    pub(in crate::aot::residual) facts: &'a crate::aot::residual::heap::Facts,
}

/// The instructions waiting to be transferred: a stack, and a bitset with one bit per pc that
/// is set while the pc is on the stack.
pub(super) struct Worklist {
    pending: Vec<usize>,
    queued: Vec<u64>,
}

impl Worklist {
    /// A worklist for `len` instructions that starts with the entry, instruction 0.
    fn starting(len: usize) -> Self {
        Self {
            pending: vec![0],
            queued: vec![0; len.div_ceil(BITS)],
        }
    }

    /// Queues `pc` unless it already waits.
    fn push(&mut self, pc: usize) {
        let (word, mask) = bit(pc);
        if self.queued[word] & mask == 0 {
            self.queued[word] |= mask;
            self.pending.push(pc);
        }
    }

    /// The instruction to transfer next, now no longer queued.
    fn pop(&mut self) -> Option<usize> {
        let pc = self.pending.pop()?;
        let (word, mask) = bit(pc);
        self.queued[word] &= !mask;
        Some(pc)
    }
}

/// The bits of a queued-pc word.
pub(super) const BITS: usize = u64::BITS as usize;

/// The word and mask of `pc`'s bit in a worklist's bitset.
pub(super) fn bit(pc: usize) -> (usize, u64) {
    (pc / BITS, 1 << (pc % BITS))
}

#[path = "fixpoint/solve.rs"]
mod solve;
pub(super) use solve::solve;

/// Joins `state`, the kinds after the instruction at `pc`, into each successor's kinds, queueing
/// every successor whose kinds changed. The last successor queued whose kinds are now `state` itself, unnarrowed, which
/// `state` already holds when it is popped next.
pub(super) fn propagate(
    cx: &Context<'_>,
    mut points: Points<'_>,
    (pc, instruction): (usize, WideInstruction),
    (state, rels): (&[Val], &LeTable),
) -> Result<Option<usize>, String> {
    let (after, mut held) = (state, None);
    if raises(instruction, state) {
        return Ok(held);
    }
    for next in successors(pc, instruction) {
        let jumps = next != pc + 1;
        let Some(narrowed) =
            crate::aot::residual::heap::narrowed(cx, state, (pc, instruction), jumps)
        else {
            continue;
        };
        // A branch the comparison's int32 ranges leave no value for is never taken: it carries no state to `next`.
        let Some(bounded) =
            crate::aot::residual::ops::bounded(cx, &narrowed, (pc, instruction), jumps)
        else {
            continue;
        };
        let state = &*trails::narrowed(&bounded, rels);
        enter(&mut points, (pc, next), state, rels, after, &mut held)?;
    }
    Ok(held)
}

/// Joins the state an edge `(pc, next)` brings into `next`, queueing `next` where its kinds or its relations changed.
/// `held` is the successor the state stays with when it is popped next (`propagate`).
fn enter(
    points: &mut Points<'_>,
    (pc, next): (usize, usize),
    state: &[Val],
    rels: &LeTable,
    after: &[Val],
    held: &mut Option<usize>,
) -> Result<(), String> {
    let (work, states, tables, heads) = points;
    if next >= states.len() {
        return Err("a jump past the function".into());
    }
    let table = heads.arriving(
        rels,
        state,
        (pc, next),
        states.reached(next).then(|| &tables[next]),
    );
    let (changed, exact) = join_edge(states, heads, (pc, next), state);
    if changed | table.is_some() {
        work.push(next);
        *held = (exact && std::ptr::eq(state, after)).then_some(next);
    }
    if let Some(table) = table {
        tables[next] = table;
    }
    Ok(())
}

/// The successors of the instruction at `pc`, in the order the rows list them.
fn successors(pc: usize, instruction: WideInstruction) -> smallvec::SmallVec<[usize; 2]> {
    let mut targets = smallvec::SmallVec::<[usize; 2]>::new();
    quench_runtime::bytecode::for_each_instruction_successor(pc, instruction, |next| {
        targets.push(next)
    });
    targets
}

/// Whether `instruction`, which leaves the kinds `after`, is a call that raises (`Val::Raised`): it has no successor,
/// so what follows it is reached only by other edges.
pub(in crate::aot::residual) fn raises(instruction: WideInstruction, after: &[Val]) -> bool {
    let result = instruction.defined_register().and_then(|result| after.get(usize::from(result)));
    result == Some(&Val::Raised)
}

/// Joins `state` into the kinds of `next`, the edge `(pc, next)`: a point one edge enters holds the state that edge
/// brings, since the edge's state only grows, so the join is the state. Only a back edge widens (a loop's head); a
/// forward one keeps the hull, so a comparison's narrowing holds. `(changed, exact)`: whether the kinds changed, and
/// whether they are now the state exactly.
fn join_edge(
    states: &mut crate::aot::residual::states::States,
    heads: &crate::aot::residual::heads::Heads,
    (pc, next): (usize, usize),
    state: &[Val],
) -> (bool, bool) {
    let combine: fn(&Val, &Val) -> Val = if next <= pc {
        Val::head_join
    } else {
        Val::hull
    };
    match heads.entered_once(next) {
        true => {
            states.set(next, state);
            (true, true)
        }
        false => states.join(next, state, combine),
    }
}

/// What a solve keeps per point: the worklist, each pc's register values and relations, and the loop heads.
pub(super) type Points<'a> = (
    &'a mut Worklist,
    &'a mut crate::aot::residual::states::States,
    &'a mut [LeTable],
    &'a crate::aot::residual::heads::Heads,
);
