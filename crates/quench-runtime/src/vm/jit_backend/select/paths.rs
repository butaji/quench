//! The paths a predicated diamond speculates through: a branch arm, the forwarding blocks an edge passes, and the
//! short circuit (a test whose edges reach one edge) that `merge` joins into its head.

use super::cost::{Uses, total_work};
use super::{BRANCH_WORK, INLINE_ARM_BLOCKS, INLINE_ARM_INSTRUCTIONS};
use cranelift_codegen::{flowgraph::ControlFlowGraph, ir};
use smallvec::SmallVec;

/// The predecessors counted before a block is known to be a join: one more than a single predecessor, so the count
/// stops at two.
const PREDECESSOR_PROBE: usize = 2;

/// One arm of a branch: its blocks, the instructions it runs, and the edge where control leaves it.
pub(super) struct Arm {
    pub(super) blocks: SmallVec<[ir::Block; INLINE_ARM_BLOCKS]>,
    pub(super) instructions: SmallVec<[ir::Inst; INLINE_ARM_INSTRUCTIONS]>,
    pub(super) exit: ir::BlockCall,
}

/// Whether `block` has one predecessor, so an edge into it is not a join.
fn single_predecessor(cfg: &ControlFlowGraph, block: ir::Block) -> bool {
    cfg.pred_iter(block).take(PREDECESSOR_PROBE).count() == 1
}

/// Whether `block` can be an arm's block: one with a single predecessor and no parameters, that ends in a jump.
fn arm_block(function: &ir::Function, cfg: &ControlFlowGraph, block: ir::Block) -> bool {
    single_predecessor(cfg, block)
        && function.dfg.block_params(block).is_empty()
        && function
            .layout
            .last_inst(block)
            .is_some_and(|last| function.dfg.insts[last].opcode() == ir::Opcode::Jump)
}

pub(super) fn arm(
    function: &ir::Function,
    cfg: &ControlFlowGraph,
    used: &Uses,
    mut block: ir::Block,
) -> Option<Arm> {
    let mut blocks = SmallVec::new();
    let mut instructions = SmallVec::new();
    let mut work = 0;
    loop {
        if !arm_block(function, cfg, block) {
            return None;
        }
        blocks.push(block);
        for inst in function.layout.block_insts(block) {
            if let ir::InstructionData::Jump { destination, .. } = function.dfg.insts[inst] {
                let next = destination.block(&function.dfg.value_lists);
                if !single_predecessor(cfg, next)
                    || destination.args(&function.dfg.value_lists).len() != 0
                {
                    return Some(Arm {
                        blocks,
                        instructions,
                        exit: destination,
                    });
                }
                block = next;
                break;
            }
            work += total_work(function, used, inst)?;
            if work > BRANCH_WORK {
                return None;
            }
            instructions.push(inst);
        }
    }
}

/// A chain of forwarding blocks an edge passes through before it reaches a block that does more than forward: each one
/// entered only by that edge, taking no parameters, running total instructions and jumping on without passing values.
pub(super) struct Forward {
    pub(super) blocks: SmallVec<[ir::Block; INLINE_ARM_BLOCKS]>,
    pub(super) instructions: SmallVec<[ir::Inst; INLINE_ARM_INSTRUCTIONS]>,
    work: usize,
    pub(super) last: ir::BlockCall,
}

fn forward(
    function: &ir::Function,
    cfg: &ControlFlowGraph,
    used: &Uses,
    edge: ir::BlockCall,
) -> Option<Forward> {
    let mut path = Forward {
        blocks: SmallVec::new(),
        instructions: SmallVec::new(),
        work: 0,
        last: edge,
    };
    loop {
        let lists = &function.dfg.value_lists;
        let block = path.last.block(lists);
        let last = function.layout.last_inst(block)?;
        let ir::InstructionData::Jump { destination, .. } = function.dfg.insts[last] else {
            return Some(path);
        };
        let single = single_predecessor(cfg, block) && path.last.args(lists).len() == 0;
        if !single || path.blocks.len() >= INLINE_ARM_BLOCKS || destination.args(lists).len() != 0 {
            return Some(path);
        }
        for inst in function
            .layout
            .block_insts(block)
            .filter(|inst| *inst != last)
        {
            path.work += total_work(function, used, inst)?;
            path.instructions.push(inst);
        }
        path.blocks.push(block);
        path.last = destination;
    }
}

/// A block that only tests, reached from `head` by `edge` (through forwarding blocks, `forward`): its own
/// instructions are total, the whole path's work stays within `BRANCH_WORK`, and it ends in a conditional branch.
/// Returns the path (its last edge's block being the test block), the branch's test and its two edges.
fn test_link(
    function: &ir::Function,
    cfg: &ControlFlowGraph,
    used: &Uses,
    edge: ir::BlockCall,
) -> Option<(Forward, ir::Value, [ir::BlockCall; 2])> {
    let mut path = forward(function, cfg, used, edge)?;
    let lists = &function.dfg.value_lists;
    let link = path.last.block(lists);
    let single = single_predecessor(cfg, link) && path.last.args(lists).len() == 0;
    let plain =
        function.dfg.block_params(link).is_empty() && Some(link) != function.layout.entry_block();
    (single && plain).then_some(())?;
    let last = function.layout.last_inst(link)?;
    let ir::InstructionData::Brif { arg, blocks, .. } = function.dfg.insts[last] else {
        return None;
    };
    for inst in function
        .layout
        .block_insts(link)
        .filter(|inst| *inst != last)
    {
        path.work += total_work(function, used, inst)?;
        path.instructions.push(inst);
    }
    path.blocks.push(link);
    (path.work <= BRANCH_WORK).then_some((path, arg, blocks))
}

/// Whether the edges `a` and `b` enter one block passing the same values.
fn same_edge(function: &ir::Function, a: ir::BlockCall, b: ir::BlockCall) -> bool {
    let lists = &function.dfg.value_lists;
    let value = |arg: ir::BlockArg| match arg {
        ir::BlockArg::Value(value) => Some(function.dfg.resolve_aliases(value)),
        _ => None,
    };
    a.block(lists) == b.block(lists)
        && a.args(lists).len() == b.args(lists).len()
        && a.args(lists)
            .zip(b.args(lists))
            .all(|(a, b)| value(a).is_some() && value(a) == value(b))
}

/// A short circuit a branch's edge starts (`shortcut`): the link's test path, the forwarding blocks `dropped` of the
/// edge that reaches the shared target, the head's other edge `shared`, the test, and the link's remaining edge `exit`.
pub(super) struct Shortcut {
    pub(super) path: Forward,
    pub(super) dropped: Forward,
    pub(super) shared: ir::BlockCall,
    pub(super) test: ir::Value,
    pub(super) inner_side: usize,
    pub(super) exit: ir::BlockCall,
}

/// The short circuit of the branch `head` takes on its edge `side` (of `outer`), where the link's test reaches the same
/// edge as the branch's other edge does (`same_edge`), and the blocks of the two paths stay apart (`disjoint`).
pub(super) fn shortcut(
    function: &ir::Function,
    cfg: &ControlFlowGraph,
    used: &Uses,
    head: ir::Block,
    side: usize,
    outer: [ir::BlockCall; 2],
) -> Option<Shortcut> {
    let shared = outer[1 - side];
    let target = forward(function, cfg, used, shared)?;
    let (path, test, inner) = test_link(function, cfg, used, outer[side])?;
    let reaches = |edge| {
        forward(function, cfg, used, edge).filter(|end| same_edge(function, end.last, target.last))
    };
    let (inner_side, dropped) = (0..inner.len()).find_map(|at| Some((at, reaches(inner[at])?)))?;
    let exit = inner[1 - inner_side];
    let ends = [
        head,
        exit.block(&function.dfg.value_lists),
        target.last.block(&function.dfg.value_lists),
    ];
    if !disjoint(ends, &path, &dropped, &target) {
        return None;
    }
    Some(Shortcut {
        path,
        dropped,
        shared,
        test,
        inner_side,
        exit,
    })
}

/// Whether a short circuit's forwarding blocks stay clear of its ends: neither the head nor the exit is among them or
/// the target's, the target's end is not among the link's, and the link's two paths never share a block.
fn disjoint(
    [head, exit, target_end]: [ir::Block; 3],
    path: &Forward,
    dropped: &Forward,
    target: &Forward,
) -> bool {
    let links = || path.blocks.iter().chain(&dropped.blocks);
    let head_or_exit = |block: &ir::Block| *block == head || *block == exit;
    !(links().chain(&target.blocks).any(head_or_exit)
        || links().any(|block| *block == target_end || target.blocks.contains(block))
        || path
            .blocks
            .iter()
            .any(|block| dropped.blocks.contains(block)))
}
