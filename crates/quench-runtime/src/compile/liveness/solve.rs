//! The liveness solver over instruction transfer masks, at the width a function's registers
//! need: most functions use fewer than 64 registers, so their transfers and live sets take
//! half the space. A function's tables hold several masks per instruction while it is
//! solved, which for a function of a few hundred thousand instructions (an emitted data
//! initializer, mandreel's `global_init`) is tens of megabytes at a load's peak.

use super::{RegisterSet, register_bit};
use crate::bitset::BitSet;
use crate::bytecode::{ControlEdge, ControlFlowLayout, Function, Op};
use crate::compile::CompileScratch;
use std::ops::{BitAnd, BitOr, BitOrAssign, Not};

/// A set of registers, one bit each, at a width that holds every register of the function.
pub(crate) trait LiveMask:
    Copy
    + Eq
    + Default
    + BitOr<Output = Self>
    + BitAnd<Output = Self>
    + Not<Output = Self>
    + BitOrAssign
    + Into<RegisterSet>
{
    /// `set` at this width; a function whose registers fit it has no wider register.
    fn narrow(set: RegisterSet) -> Self;
}

impl LiveMask for u64 {
    fn narrow(set: RegisterSet) -> Self {
        u64::try_from(set & RegisterSet::from(u64::MAX)).unwrap_or_default()
    }
}

impl LiveMask for u128 {
    fn narrow(set: RegisterSet) -> Self {
        (set & RegisterSet::from(u128::MAX))
            .as_u128()
            .unwrap_or_default()
    }
}

impl LiveMask for RegisterSet {
    fn narrow(set: RegisterSet) -> Self {
        set
    }
}

/// An instruction index in a successor table.
pub(crate) trait Pc: Copy {
    fn index(self) -> usize;
}

impl Pc for usize {
    fn index(self) -> usize {
        self
    }
}

impl Pc for u32 {
    fn index(self) -> usize {
        self as usize
    }
}

/// `analyze_successors` of wide masks, solved at the narrowest of one word, two words or a
/// whole set that holds the function's registers: most fit a word, and a set's eight words
/// cost a function of 65 to 128 registers four times a pair's on every transfer.
pub(crate) fn analyze_wide(
    function: &Function,
    transfers: &[(RegisterSet, RegisterSet)],
    successors: &crate::bytecode::Successors,
) -> Vec<RegisterSet> {
    analyze_wide_with(
        function,
        transfers,
        successors,
        &mut CompileScratch::default(),
    )
}

/// `analyze_wide`, narrowing its transfers into `scratch`'s buffers.
pub fn analyze_wide_with(
    function: &Function,
    transfers: &[(RegisterSet, RegisterSet)],
    successors: &crate::bytecode::Successors,
    scratch: &mut CompileScratch,
) -> Vec<RegisterSet> {
    match usize::from(function.registers) {
        registers if registers <= u64::BITS as usize => {
            let mut narrowed = std::mem::take(&mut scratch.narrowed_word);
            let live = analyze_narrowed::<u64>(function, transfers, successors, &mut narrowed);
            scratch.narrowed_word = narrowed;
            live
        }
        registers if registers <= u128::BITS as usize => {
            let mut narrowed = std::mem::take(&mut scratch.narrowed_pair);
            let live = analyze_narrowed::<u128>(function, transfers, successors, &mut narrowed);
            scratch.narrowed_pair = narrowed;
            live
        }
        _ => analyze_successors(function, transfers, successors),
    }
}

/// `analyze_successors` of `transfers` at the width `M`, which holds every register of the
/// function, widened back to sets. `narrowed` is the buffer the narrowed transfers are written to.
fn analyze_narrowed<M: LiveMask>(
    function: &Function,
    transfers: &[(RegisterSet, RegisterSet)],
    successors: &crate::bytecode::Successors,
    narrowed: &mut Vec<(M, M)>,
) -> Vec<RegisterSet> {
    narrowed.clear();
    narrowed.extend(
        transfers
            .iter()
            .map(|&(read, written)| (M::narrow(read), M::narrow(written))),
    );
    analyze_successors(function, narrowed.as_slice(), successors)
        .into_iter()
        .map(Into::into)
        .collect()
}

/// The registers live before each instruction of `function` and after its last, under
/// `transfers` (each instruction's uses and definitions) and its successor table, `successors`.
pub(crate) fn analyze_successors<M: LiveMask>(
    function: &Function,
    transfers: &[(M, M)],
    successors: &crate::bytecode::Successors,
) -> Vec<M> {
    // Legacy f.arguments can observe promoted parameters without a bytecode read.
    // Keep them even at terminal/exception PCs; consumers include GC and native recovery.
    // Without binding-name tables, conservatively retain every promoted parameter
    // of a function that permits legacy reflection.
    let observable = if function.has_restricted_legacy_caller_access() {
        M::default()
    } else {
        M::narrow(
            function
                .local_registers
                .iter()
                .filter(|entry| entry.local < function.params)
                .fold(RegisterSet::default(), |mask, entry| {
                    mask | register_bit(entry.register)
                }),
        )
    };
    let mut live = analyze_graph(
        transfers,
        successors.starts(),
        successors.targets(),
        successors.edges(),
        |_| observable,
    );
    add_suspended_exception_roots(function, &mut live);
    live
}

/// Solve shared instruction transfers with per-PC recovery requirements.
/// `starts` indexes a compact successor table; the final requirement describes
/// falling off the graph. Rewritten native units add their recovery floors here.
/// `kinds` gives how control reaches each successor (empty: every one in order). An
/// instruction an abrupt completion may leave by a handler reaches the handler's live-in set
/// whatever the instruction writes, since the write is not made on that edge: it is live
/// before every instruction the handler covers.
///
/// A backward problem of the one driver, `dataflow::solve`, over basic blocks: a block ends at
/// every instruction that does not just fall through to the next (a branch, an exit, or one a
/// handler covers), so a handler edge leaves from the end of its block. A block's state is the
/// pair (live after its last instruction, live into the handlers it may leave by); blocks are
/// numbered from the function's end, so the driver's lowest-first order is a reverse sweep.
pub fn analyze_graph<M: LiveMask, P: Pc>(
    transfers: &[(M, M)],
    starts: &[P],
    successors: &[P],
    kinds: &[ControlEdge],
    required: impl Fn(usize) -> M,
) -> Vec<M> {
    let length = transfers.len();
    assert_eq!(starts.len(), length + 1);
    let mut graph = LiveGraph::new(transfers, starts, successors, kinds, required);
    crate::dataflow::solve(&mut graph);
    graph.live
}

/// `analyze_graph`'s block graph. `heads` holds each block's first instruction in ascending
/// order; block `b` is `heads[heads.len() - 1 - b]`.
struct LiveGraph<'a, M, F> {
    transfers: &'a [(M, M)],
    required: F,
    heads: Vec<usize>,
    /// Each block's predecessors, sorted, at `predecessor_starts[block]..[block + 1]`.
    predecessors: Vec<usize>,
    predecessor_starts: Vec<usize>,
    /// Whether the predecessor at the same index reaches the block by a handler edge.
    handler: BitSet,
    /// What each block's last instruction reaches past the function's end: its output and
    /// thrown halves.
    exits: Vec<(M, M)>,
    /// The live set before each instruction and after the last, recorded by `transfer`.
    live: Vec<M>,
}

/// The predecessor pairs `(target block, source block, handler)` of the edges that stay within
/// the code, and each block's exit masks: the live-out of its edges that leave it.
fn exit_and_pair_edges<P: Pc, M: LiveMask>(
    starts: &[P],
    successors: &[P],
    kinds: &[ControlEdge],
    heads: &[usize],
    live: &[M],
) -> (Vec<(usize, usize, bool)>, Vec<(M, M)>) {
    let length = live.len() - 1;
    let count = heads.len();
    let is_handler = |edge: usize| kinds.get(edge) == Some(&ControlEdge::Handler);
    let block_of = |pc: usize| count - heads.partition_point(|&start| start <= pc);
    let end_of = |block: usize| heads.get(count - block).copied().unwrap_or(length);
    let mut exits = vec![(M::default(), M::default()); count];
    let mut pairs: Vec<(usize, usize, bool)> = Vec::new();
    for (block, exit) in exits.iter_mut().enumerate() {
        let last = end_of(block) - 1;
        let edges = starts[last].index()..starts[last + 1].index();
        for (edge, successor) in edges.clone().zip(&successors[edges]) {
            let target = successor.index();
            if target < length {
                pairs.push((block_of(target), block, is_handler(edge)));
            } else if target == length {
                exit.0 |= live[length];
                if is_handler(edge) {
                    exit.1 |= live[length];
                }
            }
        }
    }
    (pairs, exits)
}

/// The first instruction of each block: pc 0, every pc a jump or fall-through reaches
/// other than the next instruction, and every target that lies within the code.
fn block_heads<P: Pc>(
    starts: &[P],
    successors: &[P],
    kinds: &[ControlEdge],
    length: usize,
) -> Vec<usize> {
    let is_handler = |edge: usize| kinds.get(edge) == Some(&ControlEdge::Handler);
    let mut head = BitSet::new(length + 1);
    if length > 0 {
        head.insert(0);
    }
    for pc in 0..length {
        let (first, last) = (starts[pc].index(), starts[pc + 1].index());
        let falls_through =
            last == first + 1 && successors[first].index() == pc + 1 && !is_handler(first);
        if !falls_through {
            head.insert(pc + 1);
        }
        for successor in &successors[first..last] {
            if successor.index() < length {
                head.insert(successor.index());
            }
        }
    }
    (0..length).filter(|&pc| head.contains(pc)).collect()
}

/// The predecessor lists of the blocks, in compressed form: the predecessors of block `b` are
/// `predecessors[predecessor_starts[b]..predecessor_starts[b + 1]]`, and `handler` flags those
/// reached by a handler edge. `pairs` is sorted by target block, then source block.
fn predecessor_lists(
    pairs: Vec<(usize, usize, bool)>,
    count: usize,
) -> (Vec<usize>, BitSet, Vec<usize>) {
    let mut predecessors = Vec::with_capacity(pairs.len());
    let mut handler = BitSet::new(pairs.len());
    let mut predecessor_starts = vec![0; count + 1];
    let mut previous: Option<(usize, usize)> = None;
    for (target, block, by_handler) in pairs {
        if previous == Some((target, block)) {
            if by_handler {
                handler.insert(predecessors.len() - 1);
            }
            continue;
        }
        previous = Some((target, block));
        if by_handler {
            handler.insert(predecessors.len());
        }
        predecessors.push(block);
        predecessor_starts[target + 1] += 1;
    }
    for block in 0..count {
        predecessor_starts[block + 1] += predecessor_starts[block];
    }
    (predecessors, handler, predecessor_starts)
}

impl<'a, M: LiveMask, F: Fn(usize) -> M> LiveGraph<'a, M, F> {
    fn new<P: Pc>(
        transfers: &'a [(M, M)],
        starts: &[P],
        successors: &[P],
        kinds: &[ControlEdge],
        required: F,
    ) -> Self {
        let length = transfers.len();
        let heads = block_heads(starts, successors, kinds, length);
        let count = heads.len();
        let mut live: Vec<M> = vec![M::default(); length + 1];
        live[length] = required(length);
        let (mut pairs, exits) = exit_and_pair_edges(starts, successors, kinds, &heads, &live);
        pairs.sort_unstable();
        let (predecessors, handler, predecessor_starts) = predecessor_lists(pairs, count);
        LiveGraph {
            transfers,
            required,
            heads,
            predecessors,
            predecessor_starts,
            handler,
            exits,
            live,
        }
    }

    /// The instructions of `block`, first and one past its last.
    fn span(&self, block: usize) -> (usize, usize) {
        let count = self.heads.len();
        let index = count - 1 - block;
        (
            self.heads[index],
            self.heads
                .get(index + 1)
                .copied()
                .unwrap_or(self.transfers.len()),
        )
    }
}

impl<M: LiveMask, F: Fn(usize) -> M> crate::dataflow::Dataflow for LiveGraph<'_, M, F> {
    /// Live after the block's last instruction, and live into the handlers it may leave by.
    type State = (M, M);

    fn blocks(&self) -> usize {
        self.heads.len()
    }

    fn edges(&self, block: usize) -> &[usize] {
        &self.predecessors[self.predecessor_starts[block]..self.predecessor_starts[block + 1]]
    }

    fn entry_state(&self, block: usize) -> Option<Self::State> {
        Some(self.exits[block])
    }

    fn join(&self, into: &mut Self::State, incoming: &Self::State) -> bool {
        let joined = (into.0 | incoming.0, into.1 | incoming.1);
        let changed = joined != *into;
        *into = joined;
        changed
    }

    fn transfer(&mut self, block: usize, state: &Self::State) -> Self::State {
        let (start, end) = self.span(block);
        let last = end - 1;
        let (read, written) = self.transfers[last];
        let mut live = (self.required)(last) | read | state.1 | (state.0 & !written);
        self.live[last] = live;
        for pc in (start..last).rev() {
            let (read, written) = self.transfers[pc];
            live = (self.required)(pc) | read | (live & !written);
            self.live[pc] = live;
        }
        (live, M::default())
    }

    fn transfer_edge(&self, block: usize, target: usize, out: &Self::State) -> Self::State {
        let (first, last) = (
            self.predecessor_starts[block],
            self.predecessor_starts[block + 1],
        );
        let by_handler = self.predecessors[first..last]
            .binary_search(&target)
            .is_ok_and(|index| self.handler.contains(first + index));
        (out.0, if by_handler { out.0 } else { M::default() })
    }
}

/// Whether a frame paused at `op` can resume with an abrupt completion that enters the
/// enclosing handler: a call that throws, or a suspension point (an awaited rejection, a
/// generator's `throw` or `return`).
fn resumes_into_handler(op: Op) -> bool {
    op.control_flow_layout() == ControlFlowLayout::Call || op.suspends()
}

pub fn add_suspended_exception_roots<M: LiveMask>(function: &Function, live: &mut [M]) {
    // Most functions have no handler for an abrupt resumption to enter.
    if function.handlers.is_empty() {
        return;
    }
    let resumptions = function
        .instructions()
        .enumerate()
        .filter(|(_, instruction)| resumes_into_handler(instruction.op()))
        .map(|(pc, _)| pc);
    crate::bytecode::Handler::for_each_covering(&function.handlers, resumptions, |pc, covering| {
        for index in covering {
            let handler_live = live[function.handlers[*index].target as usize];
            live[pc + 1] |= handler_live;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bytecode::{Instr, Register, Successors};

    #[test]
    fn a_word_solve_equals_the_wide_solve_it_stands_for() {
        let bit = RegisterSet::bit;
        // A loop that reads a register before writing it: the live sets need a second sweep.
        let transfers = [
            (bit(0), bit(1)),
            (bit(1), bit(2)),
            (RegisterSet::default(), RegisterSet::default()),
        ];
        let mut program = crate::Engine::specialize_unspecialized("", "wide-solve.js").unwrap();
        let function = &mut program.functions[0];
        function.code = vec![
            Instr::new(
                Op::Move,
                Register::from_raw(1),
                Register::from_raw(0),
                Register::from_raw(0),
                0,
            ),
            Instr::new(
                Op::Move,
                Register::from_raw(2),
                Register::from_raw(1),
                Register::from_raw(0),
                0,
            ),
            Instr::new(
                Op::Jump,
                Register::from_raw(0),
                Register::from_raw(0),
                Register::from_raw(0),
                0,
            ),
        ];
        for registers in [3, u64::BITS as u16, u64::BITS as u16 + 1] {
            function.registers = registers;
            let successors = Successors::of_code(function);
            assert_eq!(
                analyze_wide(function, &transfers, &successors),
                analyze_successors(function, &transfers, &successors),
                "{registers} registers"
            );
        }
    }
}
