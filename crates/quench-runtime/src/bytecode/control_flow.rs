// The derived-row design reads successors from the row; this relation stays for the callers
// that still spell them while the compiler path is replaced.
use super::{ControlFlowLayout, Function, Instr, WideInstruction};

/// `Function::widened` of a packed instruction not yet validated: `None` where its wide index
/// is past the wide table.
pub(super) fn instruction_at(function: &Function, packed: Instr) -> Option<WideInstruction> {
    (!packed.is_wide() || packed.wide_index() < function.wide.len())
        .then(|| function.widened(packed))
}

impl Function {
    /// Every instruction of the body, its code then its wide table, decoded without trusting the
    /// code: an instruction whose wide index is past the table is skipped. Validation scans
    /// unvalidated code this way; `Function` readers over validated code scan the same sequence.
    pub(crate) fn scanned_instructions(&self) -> impl Iterator<Item = WideInstruction> + '_ {
        self.code
            .iter()
            .filter_map(|packed| instruction_at(self, *packed))
            .chain(self.wide.iter().copied())
    }
}

/// One pass over a function's instructions, plugged into `fold`. The fold owns decoding and visit
/// order; a pass supplies only its per-instruction step and its result.
pub trait Algebra {
    type Out;
    /// Called once per decoded code slot, in pc order.
    fn instr(&mut self, pc: usize, instruction: WideInstruction);
    /// Called for a code slot whose wide index is past the wide table.
    fn undecodable(&mut self, _pc: usize) {}
    /// Called once per wide-table entry, after every code slot.
    fn wide(&mut self, _instruction: WideInstruction) {}
    fn finish(self) -> Self::Out;
}

/// Folds `alg` over `function`: its code slots in pc order, then its wide table. The one decoder
/// of the instruction sequence; passes that walk it hand-written call this instead.
pub fn fold<A: Algebra>(function: &Function, mut alg: A) -> A::Out {
    for (pc, packed) in function.code.iter().enumerate() {
        match instruction_at(function, *packed) {
            Some(instruction) => alg.instr(pc, instruction),
            None => alg.undecodable(pc),
        }
    }
    for instruction in function.wide.iter().copied() {
        alg.wide(instruction);
    }
    alg.finish()
}

/// Folds `alg` over a body's instructions in pc order, for code that is not a `Function`: every
/// slot is already fixed-width, so there is no wide table and no undecodable slot.
pub fn fold_code<A: Algebra>(code: &[WideInstruction], mut alg: A) -> A::Out {
    for (pc, instruction) in code.iter().copied().enumerate() {
        alg.instr(pc, instruction);
    }
    alg.finish()
}

/// A graph's edges in compressed sparse row form: node `n`'s edges are the `targets` and `kinds`
/// at `starts[n]..starts[n + 1]`, in the order they were given for `n`.
pub(crate) struct Csr<K> {
    pub(crate) starts: Vec<usize>,
    pub(crate) targets: Vec<usize>,
    pub(crate) kinds: Vec<K>,
}

impl<K> Csr<K> {
    /// The graph of `nodes` nodes whose edges are `(from, to, kind)`, grouped by `from`.
    pub(crate) fn from_edges(nodes: usize, mut edges: Vec<(usize, usize, K)>) -> Self {
        edges.sort_by_key(|&(from, _, _)| from);
        let mut starts = vec![0; nodes + 1];
        for &(from, _, _) in &edges {
            starts[from + 1] += 1;
        }
        for node in 0..nodes {
            starts[node + 1] += starts[node];
        }
        let (targets, kinds) = edges.into_iter().map(|(_, to, kind)| (to, kind)).unzip();
        Self {
            starts,
            targets,
            kinds,
        }
    }

    /// The targets of `node`'s edges.
    pub(crate) fn of(&self, node: usize) -> &[usize] {
        &self.targets[self.starts[node]..self.starts[node + 1]]
    }
}

/// The successors of each pc of a body, as the one-block-per-pc graph `dataflow::Dataflow` reads.
/// A pc's edges are the successors inside the body: the end of the code has no block.
pub struct PcEdges(Csr<()>);

impl PcEdges {
    /// The successors of the `len` pcs of a body whose control flow is `successors`.
    pub(crate) fn of(successors: &Successors, len: usize) -> Self {
        let mut edges = Vec::new();
        for pc in 0..len {
            for (target, _) in successors.at(pc) {
                if target < len {
                    edges.push((pc, target, ()));
                }
            }
        }
        Self(Csr::from_edges(len, edges))
    }

    /// The number of blocks: one per pc.
    pub(crate) fn blocks(&self) -> usize {
        self.0.starts.len() - 1
    }

    /// The successors of the pc `pc`.
    pub(crate) fn of_pc(&self, pc: usize) -> &[usize] {
        self.0.of(pc)
    }
}

/// Whether every edge into `pc` is the fall-through of the instruction at `pc - 1`: no jump,
/// branch table entry or exception handler targets it, so a record pair fused from `pc - 1`
/// and `pc` leaves nothing else arriving at the second expecting the first's result.
pub fn entered_only_by_fallthrough(function: &Function, pc: usize) -> bool {
    let Some(previous) = pc.checked_sub(1) else {
        return false;
    };
    if function
        .handlers
        .iter()
        .any(|handler| handler.target as usize == pc)
    {
        return false;
    }
    !function
        .instructions()
        .enumerate()
        .any(|(at, instruction)| {
            at != previous && {
                let mut enters = false;
                for_each_instruction_successor(at, instruction, |successor| {
                    enters |= successor == pc
                });
                enters
            }
        })
}

/// The PCs of a branch table's `Jump` entries: its cases, then the default.
pub fn branch_table_entries(
    pc: usize,
    instruction: WideInstruction,
) -> std::ops::RangeInclusive<usize> {
    pc + 1..=pc + 1 + instruction.imm() as usize
}

/// The jump target of an instruction whose layout may continue there (`Jump`,
/// `ConditionalJump`); `None` for every other layout, branch tables included.
pub fn jump_edge(instruction: WideInstruction) -> Option<usize> {
    instruction
        .op()
        .control_flow_layout()
        .jumps()
        .then(|| instruction.jump_target() as usize)
}

/// Whether control may continue from `pc` to `pc + 1` by an ordinary successor.
pub fn falls_into_next(pc: usize, instruction: WideInstruction) -> bool {
    let mut falls = false;
    for_each_instruction_successor(pc, instruction, |successor| falls |= successor == pc + 1);
    falls
}

/// Visit the ordinary instruction successors from the opcode's generated control-flow
/// layout. Exception handlers are separate edges owned by `Function::for_each_successor`.
pub fn for_each_instruction_successor(
    pc: usize,
    instruction: WideInstruction,
    mut successor: impl FnMut(usize),
) {
    match instruction.op().control_flow_layout() {
        ControlFlowLayout::Jump => successor(instruction.jump_target() as usize),
        ControlFlowLayout::ConditionalJump => {
            successor(pc + 1);
            successor(instruction.jump_target() as usize);
        }
        ControlFlowLayout::BranchTable => branch_table_entries(pc, instruction).for_each(successor),
        ControlFlowLayout::Terminal => {}
        ControlFlowLayout::Call | ControlFlowLayout::Fallthrough
            if instruction.returns_from_frame() => {}
        ControlFlowLayout::Call | ControlFlowLayout::Fallthrough => successor(pc + 1),
    }
}

/// The ordinary successors `for_each_instruction_successor` visits, collected in visit order.
pub fn instruction_successors(
    pc: usize,
    instruction: WideInstruction,
) -> smallvec::SmallVec<[usize; 2]> {
    let mut targets = smallvec::SmallVec::new();
    for_each_instruction_successor(pc, instruction, |target| targets.push(target));
    targets
}

/// The PCs of `instructions` control reaches from `starts` by ordinary successors.
pub fn reachable_from(
    instructions: &[WideInstruction],
    starts: impl IntoIterator<Item = usize>,
) -> crate::bitset::BitSet {
    let mut reached = crate::bitset::BitSet::new(instructions.len());
    let mut pending: Vec<usize> = starts.into_iter().collect();
    while let Some(pc) = pending.pop() {
        if pc >= instructions.len() || reached.contains(pc) {
            continue;
        }
        reached.insert(pc);
        for_each_instruction_successor(pc, instructions[pc], |successor| pending.push(successor));
    }
    reached
}

/// Pushes the targets of a branch table's entries of `pc` onto `work`, when each entry is an
/// unconditional jump; false, with the entries after the failing one not pushed, when one is not.
fn push_branch_table_entries(
    function: &Function,
    pc: usize,
    instruction: WideInstruction,
    work: &mut Vec<usize>,
) -> bool {
    for entry in branch_table_entries(pc, instruction) {
        let Some(entry_instruction) = function
            .code
            .get(entry)
            .and_then(|packed| instruction_at(function, *packed))
        else {
            return false;
        };
        if !entry_instruction
            .op()
            .traits()
            .has(super::Traits::UNCONDITIONAL_JUMP)
        {
            return false;
        }
        work.push(entry);
    }
    true
}

pub(super) fn is_bounded(function: &Function) -> bool {
    let code = &function.code;
    let mut reachable = crate::bitset::BitSet::new(code.len());
    let mut work = vec![0usize];
    work.extend(function.handlers.iter().flat_map(|handler| {
        std::iter::once(handler.target as usize)
            .chain(handler.return_target.map(|target| target as usize))
    }));
    while let Some(pc) = work.pop() {
        if pc >= code.len() {
            return false;
        }
        if reachable.contains(pc) {
            continue;
        }
        reachable.insert(pc);
        let Some(instruction) = instruction_at(function, code[pc]) else {
            return false;
        };
        match instruction.op().control_flow_layout() {
            ControlFlowLayout::Jump => work.push(instruction.jump_target() as usize),
            ControlFlowLayout::ConditionalJump => {
                work.push(instruction.jump_target() as usize);
                work.push(pc + 1);
            }
            ControlFlowLayout::BranchTable => {
                if !push_branch_table_entries(function, pc, instruction, &mut work) {
                    return false;
                }
            }
            ControlFlowLayout::Terminal => {}
            ControlFlowLayout::Call | ControlFlowLayout::Fallthrough
                if instruction.returns_from_frame() => {}
            ControlFlowLayout::Call | ControlFlowLayout::Fallthrough => work.push(pc + 1),
        }
    }
    true
}

/// How control reaches a successor: in order, or by an abrupt completion that a
/// handler covering the instruction catches (or a `finally` return resumes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlEdge {
    Normal,
    Handler,
}

impl super::Handler {
    /// Visits each of the ascending `pcs` with the indices of the handlers covering it, in table
    /// order. One sweep over the handlers in order of their starts, so a function with many try
    /// statements costs its pcs plus its handlers times their nesting, not its whole handler
    /// table at every pc.
    pub(crate) fn for_each_covering(
        handlers: &[Self],
        pcs: impl IntoIterator<Item = usize>,
        mut visit: impl FnMut(usize, &[usize]),
    ) {
        if handlers.is_empty() {
            return pcs.into_iter().for_each(|pc| visit(pc, &[]));
        }
        let mut order = (0..handlers.len()).collect::<Vec<_>>();
        order.sort_by_key(|&index| handlers[index].start);
        let mut pending = order.into_iter().peekable();
        let mut active = Vec::<usize>::new();
        for pc in pcs {
            let at = pc_index(pc);
            active.retain(|&index| handlers[index].end > at);
            while let Some(index) = pending.next_if(|&index| handlers[index].start <= at) {
                if handlers[index].end > at {
                    active.insert(active.partition_point(|&other| other < index), index);
                }
            }
            visit(pc, &active);
        }
    }
}

/// The successors a handler covering an instruction adds: its target, and the return
/// target a `finally` resumes.
fn handler_successors(handler: &super::Handler, successor: &mut impl FnMut(usize, ControlEdge)) {
    successor(handler.target as usize, ControlEdge::Handler);
    if let Some(target) = handler.return_target {
        successor(target as usize, ControlEdge::Handler);
    }
}

/// Every instruction's successors, normally or through a handler covering it, listed once
/// for a pass over the whole function (`Handler::for_each_covering`). `pc + 1` stands for the
/// function's end after its last instruction.
#[derive(Debug, PartialEq, Eq, Default)]
pub struct Successors {
    /// Where each pc's successors begin in `targets`, with one entry past the last pc.
    starts: Vec<u32>,
    targets: Vec<u32>,
    edges: Vec<ControlEdge>,
}

impl Successors {
    pub(crate) fn of(function: &Function, instructions: &[WideInstruction]) -> Self {
        let mut table = Self::default();
        table.fill(function, instructions.len(), |pc| instructions[pc]);
        table
    }

    /// The successors of a body with no handlers: its ordinary edges only.
    pub(crate) fn plain(instructions: &[WideInstruction]) -> Self {
        let mut table = Self::default();
        for (pc, instruction) in instructions.iter().enumerate() {
            table.starts.push(pc_index(table.targets.len()));
            for_each_instruction_successor(pc, *instruction, |target| {
                table.targets.push(pc_index(target));
                table.edges.push(ControlEdge::Normal);
            });
        }
        table.starts.push(pc_index(table.targets.len()));
        table
    }

    /// Refills this table with the successors of `function`'s code as it stands, as `of_code`
    /// computes them, reusing the table's buffers.
    pub(crate) fn refill(&mut self, function: &Function) {
        self.fill(function, function.code.len(), |pc| {
            function.instruction_at(pc)
        });
    }

    /// Clears the table and writes the successors of the `length` instructions `instruction`
    /// gives, normally or through a handler covering them (`Handler::for_each_covering`).
    fn fill(
        &mut self,
        function: &Function,
        length: usize,
        instruction: impl Fn(usize) -> WideInstruction,
    ) {
        let handlers = &function.handlers;
        self.starts.clear();
        self.targets.clear();
        self.edges.clear();
        self.starts.reserve(length + 1);
        self.targets.reserve(length);
        self.edges.reserve(length);
        super::Handler::for_each_covering(handlers, 0..length, |pc, covering| {
            self.starts.push(pc_index(self.targets.len()));
            let mut push = |target, edge| {
                self.targets.push(pc_index(target));
                self.edges.push(edge);
            };
            for_each_instruction_successor(pc, instruction(pc), |target| {
                push(target, ControlEdge::Normal)
            });
            for &index in covering {
                handler_successors(&handlers[index], &mut push);
            }
        });
        self.starts.push(pc_index(self.targets.len()));
    }

    /// The successor table of `function`'s code as it stands.
    pub(crate) fn of_code(function: &Function) -> Self {
        let mut table = Self::default();
        table.refill(function);
        table
    }

    /// The successors of the instruction at `pc`, with how control reaches each.
    #[inline]
    pub(crate) fn at(&self, pc: usize) -> impl Iterator<Item = (usize, ControlEdge)> + '_ {
        let range = self.starts[pc] as usize..self.starts[pc + 1] as usize;
        self.targets[range.clone()]
            .iter()
            .map(|&target| target as usize)
            .zip(self.edges[range].iter().copied())
    }

    /// Where each pc's successors begin in `targets`, with one entry past the last pc.
    pub(crate) fn starts(&self) -> &[u32] {
        &self.starts
    }

    /// How control reaches each of `targets`, in the same order.
    pub(crate) fn edges(&self) -> &[ControlEdge] {
        &self.edges
    }

    /// Every pc's successor targets, in pc order.
    pub(crate) fn targets(&self) -> &[u32] {
        &self.targets
    }

    /// Whether each pc of a function of `len` instructions (and its end, at `len`) starts a basic block:
    /// the entry, every successor other than an instruction's own sole fall-through, and the pc after
    /// every instruction that does not only fall through. Control enters a block only at its start, and
    /// an instruction a handler covers ends its block. The one leader rule every block analysis reads.
    pub(crate) fn leaders(&self, len: usize) -> crate::bitset::BitSet {
        let mut leader = crate::bitset::BitSet::new(len + 1);
        leader.insert(0);
        for pc in 0..len {
            let mut only_falls_through = true;
            let mut falls_through = false;
            self.at(pc).for_each(|(successor, edge)| {
                if successor == pc + 1 && edge == ControlEdge::Normal {
                    falls_through = true;
                } else {
                    only_falls_through = false;
                    leader.checked_insert(successor);
                }
            });
            if !(only_falls_through && falls_through) {
                leader.insert(pc + 1);
            }
        }
        leader
    }
}

fn pc_index(pc: usize) -> u32 {
    u32::try_from(pc).expect("a function's pcs fit u32")
}

impl Function {
    /// Every control transfer of the function to an instruction at or before its source, as
    /// (target, source): jumps, branch table entries (which are jumps), and exception and
    /// `finally` continuations, taken from the last instruction their range covers.
    pub(crate) fn backward_transfers(&self) -> Vec<(usize, usize)> {
        // The jumps are the body's back edges, listed by source; the handler edges below are the
        // transfers `back_edges` does not cover.
        let mut transfers: Vec<(usize, usize)> = self
            .back_edges()
            .map(|(source, target)| (target, source))
            .collect();
        for handler in self.handlers.iter() {
            let last = handler.end.saturating_sub(1) as usize;
            for target in std::iter::once(handler.target).chain(handler.return_target) {
                if target as usize <= last {
                    transfers.push((target as usize, last));
                }
            }
        }
        transfers
    }
}

/// Whether the instruction at `pc` may run more than once in one activation. A cycle through
/// `pc` must leave it for an instruction before it, by a transfer from at or after `pc` to at
/// or before it, which `backward` (`Function::backward_transfers`) lists.
pub fn may_repeat(backward: &[(usize, usize)], pc: usize) -> bool {
    backward
        .iter()
        .any(|&(target, source)| target <= pc && pc <= source)
}
