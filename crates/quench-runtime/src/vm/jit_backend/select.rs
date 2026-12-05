//! Predicate small diamonds of total integer operations and bit representations.
//! Memory, calls, traps and conversions with observable failure remain control flow.

use cranelift_codegen::{
    bitset::CompoundBitSet,
    cursor::{Cursor, FuncCursor},
    entity::EntityRef,
    flowgraph::ControlFlowGraph,
    ir::{self, InstBuilder},
};
use smallvec::SmallVec;

// A conditional branch and its join jump pay for up to two speculated integer
// operations on the unselected arm. Cranelift folds constants and narrowing.
const BRANCH_WORK: usize = 2;
// Inline capacities cover small diamonds; larger paths and joins grow normally.
const INLINE_ARM_BLOCKS: usize = 4;
const INLINE_ARM_INSTRUCTIONS: usize = 8;

struct Arm {
    blocks: SmallVec<[ir::Block; INLINE_ARM_BLOCKS]>,
    instructions: SmallVec<[ir::Inst; INLINE_ARM_INSTRUCTIONS]>,
    exit: ir::BlockCall,
}

fn constant(function: &ir::Function, value: ir::Value) -> bool {
    let ir::ValueDef::Result(inst, _) = function.dfg.value_def(function.dfg.resolve_aliases(value))
    else {
        return false;
    };
    function.dfg.insts[inst].opcode() == ir::Opcode::Iconst
}

/// Resolve aliases before recording uses, including successor arguments. Rewrites
/// only reuse existing live operands; newly created results are charged below.
struct Uses {
    live: CompoundBitSet,
    original_values: usize,
}

fn used_values(function: &ir::Function) -> Uses {
    let original_values = function.dfg.num_values();
    let mut live: CompoundBitSet = CompoundBitSet::with_capacity(original_values);
    for block in function.layout.blocks() {
        for inst in function.layout.block_insts(block) {
            for value in function.dfg.inst_values(inst) {
                live.insert(function.dfg.resolve_aliases(value).index());
            }
        }
    }
    if let Some(labels) = &function.dfg.values_labels {
        for value in labels.keys() {
            live.insert(function.dfg.resolve_aliases(*value).index());
        }
    }
    Uses {
        live,
        original_values,
    }
}

/// Whether `inst` is a total integer operation (no memory, call, trap or failing conversion) on at most 64 bits,
/// and whether it only changes the representation of its operand.
fn total(function: &ir::Function, inst: ir::Inst) -> Option<bool> {
    let opcode = function.dfg.insts[inst].opcode();
    let representation = matches!(
        opcode,
        ir::Opcode::Ireduce | ir::Opcode::Uextend | ir::Opcode::Sextend | ir::Opcode::Bitcast
    );
    let integer = matches!(
        opcode,
        ir::Opcode::Iconst
            | ir::Opcode::Iadd
            | ir::Opcode::Isub
            | ir::Opcode::Band
            | ir::Opcode::Bor
            | ir::Opcode::Bxor
            | ir::Opcode::Ishl
            | ir::Opcode::Ushr
            | ir::Opcode::Sshr
            | ir::Opcode::Icmp
            | ir::Opcode::Select
    );
    (representation || integer).then_some(())?;
    let narrow = |ty: ir::Type| ty.bits() <= ir::types::I64.bits();
    let results = function.dfg.inst_results(inst).iter().all(|value| {
        let ty = function.dfg.value_type(*value);
        (ty.is_int() || (opcode == ir::Opcode::Bitcast && ty.is_float())) && narrow(ty)
    });
    // Icmp's I8 result alone does not bound its operand width. Keep
    // wide/vector comparisons and select conditions out of this cost model.
    let operands = !matches!(opcode, ir::Opcode::Icmp | ir::Opcode::Select)
        || function.dfg.inst_args(inst).iter().all(|value| {
            let ty = function.dfg.value_type(*value);
            ty.is_int() && narrow(ty)
        });
    (results && operands).then_some(representation)
}

/// The speculation work of the total instruction `inst` (`total`): 0 or 1, or None where it is not total.
fn total_work(function: &ir::Function, used: &Uses, inst: ir::Inst) -> Option<usize> {
    let representation = total(function, inst)?;
    // Pure unused boxing can precede a predicate before egraph cleanup.
    // Keep every instruction and all effect exclusions; only discount
    // genuinely unused total work. New SSA results are conservatively live.
    let live = function.dfg.inst_results(inst).iter().any(|value| {
        let index = function.dfg.resolve_aliases(*value).index();
        index >= used.original_values || used.live.contains(index)
    });
    let opcode = function.dfg.insts[inst].opcode();
    let folded = function
        .dfg
        .inst_args(inst)
        .iter()
        .all(|value| constant(function, *value));
    Some(usize::from(
        live && opcode != ir::Opcode::Iconst && !representation && !folded,
    ))
}

/// The blocks an edge passes through before it reaches a block that does more than forward: each one entered only by
/// that edge, taking no parameters, running total instructions (`total_work`) and jumping on without passing values.
/// Returns those blocks, their instructions with their work, and the last edge (to the first non-forwarding block).
struct Forward {
    blocks: SmallVec<[ir::Block; INLINE_ARM_BLOCKS]>,
    instructions: SmallVec<[ir::Inst; INLINE_ARM_INSTRUCTIONS]>,
    work: usize,
    last: ir::BlockCall,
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
        let Some(last) = function.layout.last_inst(block) else {
            return None;
        };
        let ir::InstructionData::Jump { destination, .. } = function.dfg.insts[last] else {
            return Some(path);
        };
        let single = cfg.pred_iter(block).take(2).count() == 1 && path.last.args(lists).len() == 0;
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
    let single = cfg.pred_iter(link).take(2).count() == 1 && path.last.args(lists).len() == 0;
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

/// Merges a conditional branch with the test block (`test_link`) one of its edges leads to, where one of the link's
/// edges reaches the same edge (`same_edge`, through forwarding blocks) as the branch's other edge `shared`: the head
/// then takes `shared` where either test sends control there, and the link's remaining edge otherwise. A short
/// circuit (`a || b`, `a && b`) over total values becomes one test, the link's work speculated in the head.
fn merge_link(
    function: &mut ir::Function,
    cfg: &ControlFlowGraph,
    used: &Uses,
    head: ir::Block,
) -> bool {
    let Some(branch) = function.layout.last_inst(head) else {
        return false;
    };
    let ir::InstructionData::Brif {
        arg, blocks: outer, ..
    } = function.dfg.insts[branch]
    else {
        return false;
    };
    for side in 0..2 {
        let shared = outer[1 - side];
        let Some(target) = forward(function, cfg, used, shared) else {
            continue;
        };
        let Some((path, test, inner)) = test_link(function, cfg, used, outer[side]) else {
            continue;
        };
        let reaches = |edge| {
            forward(function, cfg, used, edge)
                .filter(|end| same_edge(function, end.last, target.last))
        };
        let Some((inner_side, dropped)) = (0..2).find_map(|at| Some((at, reaches(inner[at])?)))
        else {
            continue;
        };
        let blocks = || {
            path.blocks
                .iter()
                .chain(&dropped.blocks)
                .chain(&target.blocks)
        };
        let exit = inner[1 - inner_side];
        let ends = [
            head,
            exit.block(&function.dfg.value_lists),
            target.last.block(&function.dfg.value_lists),
        ];
        let removed = || path.blocks.iter().chain(&dropped.blocks);
        if blocks().any(|block| ends[..2].contains(block))
            || removed().any(|block| ends[2] == *block || target.blocks.contains(block))
            || path
                .blocks
                .iter()
                .any(|block| dropped.blocks.contains(block))
        {
            continue;
        }
        merge(
            function,
            branch,
            (arg, side == 1),
            (test, inner_side == 0),
            [shared, exit],
            &path.instructions,
        );
        for block in path.blocks.iter().chain(&dropped.blocks) {
            function.layout.remove_block_and_insts(*block);
        }
        return true;
    }
    false
}

/// Places the total instruction `inst` before `branch`, or, where an instruction of the branch's block before it
/// already computes the same operation on the same operands, makes its result that one's.
fn hoist(function: &mut ir::Function, inst: ir::Inst, branch: ir::Inst) {
    let block = function.layout.inst_block(branch).expect("a placed branch");
    let [result] = function.dfg.inst_results(inst) else {
        return function.layout.insert_inst(inst, branch);
    };
    let (result, ty) = (*result, function.dfg.value_type(*result));
    let pool = &function.dfg.value_lists;
    let same = function
        .layout
        .block_insts(block)
        .take_while(|at| *at != branch)
        .find(|at| {
            let results = function.dfg.inst_results(*at);
            function.dfg.insts[*at].eq(&function.dfg.insts[inst], pool)
                && results.len() == 1
                && function.dfg.value_type(results[0]) == ty
        });
    match same {
        Some(at) => {
            let existing = function.dfg.first_result(at);
            function.dfg.clear_results(inst);
            function.dfg.change_to_alias(result, existing);
        }
        None => function.layout.insert_inst(inst, branch),
    }
}

/// The 0/1 truth of a test `value` taken where it is non-zero (`nonzero`) or zero: a comparison's own result, or its
/// complement compared again, so no boolean is compared with 0.
fn truth(cursor: &mut FuncCursor, (value, nonzero): (ir::Value, bool)) -> ir::Value {
    let value = cursor.func.dfg.resolve_aliases(value);
    if let ir::ValueDef::Result(inst, _) = cursor.func.dfg.value_def(value)
        && let ir::InstructionData::IntCompare { cond, args, .. } = cursor.func.dfg.insts[inst]
    {
        return if nonzero {
            value
        } else {
            cursor
                .ins()
                .icmp(ir::condcodes::CondCode::complement(cond), args[0], args[1])
        };
    }
    let cc = if nonzero {
        ir::condcodes::IntCC::NotEqual
    } else {
        ir::condcodes::IntCC::Equal
    };
    cursor.ins().icmp_imm_u(cc, value, 0)
}

/// Moves the link's `instructions` before `branch` and makes it branch to `edges[0]` where the head's test or the
/// link's test sends control there (each test with whether a non-zero value does), else to `edges[1]`.
fn merge(
    function: &mut ir::Function,
    branch: ir::Inst,
    head: (ir::Value, bool),
    link: (ir::Value, bool),
    edges: [ir::BlockCall; 2],
    instructions: &[ir::Inst],
) {
    for inst in instructions {
        function.layout.remove_inst(*inst);
        hoist(function, *inst, branch);
    }
    let mut cursor = FuncCursor::new(function);
    cursor.goto_inst(branch);
    let (first, second) = (truth(&mut cursor, head), truth(&mut cursor, link));
    let either = cursor.ins().bor(first, second);
    let lists = &mut cursor.func.dfg.value_lists;
    let edges = edges.map(|edge| edge.deep_clone(lists));
    cursor.func.dfg.insts[branch] = ir::InstructionData::Brif {
        opcode: ir::Opcode::Brif,
        arg: either,
        blocks: edges,
    };
}

/// Merges each chain of short-circuit tests over total values into one test (`merge_link`), except at the heads in
/// `skipped`. Merging only removes edges, so the original CFG stays conservative for its single-entry tests. Returns
/// the heads that merged.
fn merge_tests(function: &mut ir::Function, skipped: &[ir::Block]) -> Vec<ir::Block> {
    let used = used_values(function);
    let cfg = ControlFlowGraph::with_function(function);
    let heads: Vec<_> = function
        .layout
        .blocks()
        .filter(|head| !skipped.contains(head))
        .collect();
    let mut merged = Vec::new();
    for head in heads {
        while function.layout.is_block_inserted(head) && merge_link(function, &cfg, &used, head) {
            if merged.last() != Some(&head) {
                merged.push(head);
            }
        }
    }
    merged
}

/// Whether `head` still ends in a conditional branch.
fn branches(function: &ir::Function, head: ir::Block) -> bool {
    let last = function
        .layout
        .is_block_inserted(head)
        .then(|| function.layout.last_inst(head))
        .flatten();
    last.is_some_and(|inst| function.dfg.insts[inst].opcode() == ir::Opcode::Brif)
}

fn arm(
    function: &ir::Function,
    cfg: &ControlFlowGraph,
    used: &Uses,
    mut block: ir::Block,
) -> Option<Arm> {
    let mut blocks = SmallVec::new();
    let mut instructions = SmallVec::new();
    let mut work = 0;
    loop {
        if cfg.pred_iter(block).take(2).count() != 1 || !function.dfg.block_params(block).is_empty()
        {
            return None;
        }
        let last = function.layout.last_inst(block)?;
        if function.dfg.insts[last].opcode() != ir::Opcode::Jump {
            return None;
        }
        blocks.push(block);
        for inst in function.layout.block_insts(block) {
            if let ir::InstructionData::Jump { destination, .. } = function.dfg.insts[inst] {
                let next = destination.block(&function.dfg.value_lists);
                if cfg.pred_iter(next).take(2).count() != 1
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

/// The pass after Cranelift folds known branches (`Context::after_branches`): merges each chain of short-circuit
/// tests (`merge_tests`), then predicates the diamonds the merged tests leave (`convert`). Returns whether it changed
/// the graph.
///
/// A merge pays only where its head then stops branching: a merged test still branching materializes both truths,
/// joins them and tests the join, more instructions than the two tests it replaced (the first of which often decides
/// alone). Each round therefore merges and predicates a copy, and the heads that still branch there are skipped in
/// the next round; the first round with none left is kept. The skipped heads only grow, so the rounds end.
#[quench_macros::test_visible]
pub(super) fn after_branches(function: &mut ir::Function) -> bool {
    let mut skipped = Vec::new();
    loop {
        let mut trial = function.clone();
        let merged = merge_tests(&mut trial, &skipped);
        if merged.is_empty() {
            return false;
        }
        convert(&mut trial);
        let before = skipped.len();
        skipped.extend(merged.into_iter().filter(|head| branches(&trial, *head)));
        if skipped.len() == before {
            *function = trial;
            return true;
        }
    }
}

// HAND-WRITTEN [emits machine code by hand]
// Why: rewrites branch arms into a single head edge by hand, emitting the control flow itself.
// Delete by: a row's Emit projection through the emit driver (compiled/emit_machine) should own the branch layout.
#[quench_macros::test_visible]
pub(super) fn convert(function: &mut ir::Function) -> usize {
    // Replacing two arm edges by one head edge only reduces join indegrees.
    // The original CFG therefore remains conservative for single-entry tests.
    let used = used_values(function);
    let cfg = ControlFlowGraph::with_function(function);
    let heads: Vec<_> = function.layout.blocks().collect();
    let mut converted = 0;
    for head in heads {
        if !function.layout.is_block_inserted(head) {
            continue;
        }
        let Some(branch) = function.layout.last_inst(head) else {
            continue;
        };
        let ir::InstructionData::Brif { arg, blocks, .. } = function.dfg.insts[branch] else {
            continue;
        };
        if blocks
            .iter()
            .any(|edge| edge.args(&function.dfg.value_lists).len() != 0)
        {
            continue;
        }
        let Some(left) = arm(
            function,
            &cfg,
            &used,
            blocks[0].block(&function.dfg.value_lists),
        ) else {
            continue;
        };
        let Some(right) = arm(
            function,
            &cfg,
            &used,
            blocks[1].block(&function.dfg.value_lists),
        ) else {
            continue;
        };
        let join = left.exit.block(&function.dfg.value_lists);
        if join != right.exit.block(&function.dfg.value_lists) || join == head {
            continue;
        }
        // A branch whose two edges reach one block gives that block one predecessor
        // branch, so both arms name the same blocks; removing them twice would unlink the
        // whole layout. The CFG counts no edge into the entry block either.
        let entry = function.layout.entry_block();
        if left.blocks.iter().any(|block| right.blocks.contains(block))
            || left
                .blocks
                .iter()
                .chain(&right.blocks)
                .any(|block| Some(*block) == entry)
        {
            continue;
        }
        let pairs: Vec<_> = left
            .exit
            .args(&function.dfg.value_lists)
            .zip(right.exit.args(&function.dfg.value_lists))
            .collect();
        if pairs
            .iter()
            .any(|(a, b)| !matches!((a, b), (ir::BlockArg::Value(_), ir::BlockArg::Value(_))))
        {
            continue;
        }
        let selects = pairs
            .iter()
            .filter(|(a, b)| match (a, b) {
                (ir::BlockArg::Value(a), ir::BlockArg::Value(b)) => {
                    function.dfg.resolve_aliases(*a) != function.dfg.resolve_aliases(*b)
                }
                _ => false,
            })
            .count();
        if selects > BRANCH_WORK {
            continue;
        }
        for inst in left.instructions.iter().chain(&right.instructions) {
            function.layout.remove_inst(*inst);
            function.layout.insert_inst(*inst, branch);
        }
        let mut cursor = FuncCursor::new(function);
        cursor.goto_inst(branch);
        let values: Vec<_> = pairs
            .into_iter()
            .map(|(a, b)| {
                let (ir::BlockArg::Value(a), ir::BlockArg::Value(b)) = (a, b) else {
                    unreachable!()
                };
                let a = cursor.func.dfg.resolve_aliases(a);
                let b = cursor.func.dfg.resolve_aliases(b);
                ir::BlockArg::Value(if a == b {
                    a
                } else {
                    cursor.ins().select(arg, a, b)
                })
            })
            .collect();
        let destination = cursor.func.dfg.block_call(join, &values);
        cursor.func.dfg.insts[branch] = ir::InstructionData::Jump {
            opcode: ir::Opcode::Jump,
            destination,
        };
        for block in left.blocks.iter().chain(&right.blocks) {
            cursor.func.layout.remove_block_and_insts(*block);
        }
        converted += 1;
    }
    converted
}
