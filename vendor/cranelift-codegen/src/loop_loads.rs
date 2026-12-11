//! Quench: loop-invariant loads move to the loop's preheader.
//!
//! Cranelift's egraph hoists pure values only; a load stays in its block, so a loop re-reads a field
//! or an array header every iteration although no instruction of the loop writes it. A load of the
//! loop header moves to the preheader when its address is defined outside the loop and no
//! instruction of the loop writes its alias region (no store to the region, no call and no fence).
//! The header runs whenever the loop is entered and the preheader enters it unconditionally, so the
//! load runs exactly as before on entry: a load that would trap traps at the same point, with only
//! pure instructions between. The scan of a header stops at its first effect that stays.
use crate::flowgraph::ControlFlowGraph;
use crate::inst_predicates::has_side_effect;
use crate::ir::{AliasRegion, Block, Function, Inst, InstructionData, Opcode, Value, ValueDef};
use crate::loop_analysis::{Loop, LoopAnalysis};
use alloc::vec::Vec;
use cranelift_entity::EntitySet;

/// The memory a loop's instructions may write: every region, or the listed ones.
enum Writes {
    All,
    Regions(Vec<AliasRegion>),
}

impl Writes {
    fn of(func: &Function, blocks: &[Block]) -> Self {
        let mut regions = Vec::new();
        for &block in blocks {
            for inst in func.layout.block_insts(block) {
                let data = &func.dfg.insts[inst];
                let opcode = data.opcode();
                if opcode.is_call() || fences(opcode) {
                    return Self::All;
                }
                if opcode.can_store() {
                    // An untagged store may alias every region (`alias_analysis::classify`).
                    let Some(region) = data.alias_region(&func.dfg) else {
                        return Self::All;
                    };
                    if !regions.contains(&region) {
                        regions.push(region);
                    }
                }
            }
        }
        Self::Regions(regions)
    }

    /// Whether a load of `region` may read a value the loop wrote: an untagged load reads every region.
    fn writes(&self, region: Option<AliasRegion>) -> bool {
        match (self, region) {
            (Self::Regions(regions), Some(region)) => regions.contains(&region),
            _ => true,
        }
    }
}

fn fences(opcode: Opcode) -> bool {
    matches!(
        opcode,
        Opcode::AtomicRmw
            | Opcode::AtomicCas
            | Opcode::AtomicLoad
            | Opcode::AtomicStore
            | Opcode::Fence
            | Opcode::Debugtrap
            | Opcode::SequencePoint
    )
}

/// Moves each loop's invariant header loads to its preheader. Only instructions move: the blocks,
/// and so the control-flow graph, the dominator tree and the loops, stay as they were.
pub(crate) fn run(func: &mut Function, cfg: &ControlFlowGraph, loops: &LoopAnalysis) {
    for lp in loops.loops() {
        hoist(func, cfg, loops, lp);
    }
}

fn hoist(func: &mut Function, cfg: &ControlFlowGraph, loops: &LoopAnalysis, lp: Loop) {
    let header = loops.loop_header(lp);
    let Some(jump) = preheader_jump(func, cfg, loops, lp) else {
        return;
    };
    let blocks: Vec<Block> = func.layout.blocks().filter(|&block| loops.is_in_loop(block, lp)).collect();
    let writes = Writes::of(func, &blocks);
    if matches!(writes, Writes::All) {
        return;
    }
    // The loads this loop moves out, which a later load of the header may address through.
    let mut moved = EntitySet::<Inst>::new();
    let mut invariant = Vec::new();
    for inst in func.layout.block_insts(header) {
        let load = match func.dfg.insts[inst] {
            InstructionData::Load { opcode, arg, .. } if !fences(opcode) => {
                !writes.writes(func.dfg.insts[inst].alias_region(&func.dfg))
                    && outside(func, loops, lp, arg, &moved)
            }
            _ => false,
        };
        if load {
            invariant.push(inst);
            moved.insert(inst);
        } else if has_side_effect(func, inst) || func.dfg.insts[inst].opcode().can_load() {
            break;
        }
    }
    for inst in invariant {
        func.layout.remove_inst(inst);
        func.layout.insert_inst(inst, jump);
    }
}

/// The entry jump of `lp`'s preheader: the header's one predecessor outside the loop, where that
/// predecessor ends in an unconditional jump to the header.
fn preheader_jump(func: &Function, cfg: &ControlFlowGraph, loops: &LoopAnalysis, lp: Loop) -> Option<Inst> {
    let header = loops.loop_header(lp);
    let mut outside = cfg.pred_iter(header).filter(|edge| !loops.is_in_loop(edge.block, lp));
    let edge = outside.next()?;
    let single = outside.next().is_none();
    (single && func.dfg.insts[edge.inst].opcode() == Opcode::Jump).then_some(edge.inst)
}

/// Whether `value` holds the same value on every iteration of `lp`: defined outside it, or by a
/// load of its header this pass moves out of it (`moved`).
fn outside(func: &Function, loops: &LoopAnalysis, lp: Loop, value: Value, moved: &EntitySet<Inst>) -> bool {
    match func.dfg.value_def(func.dfg.resolve_aliases(value)) {
        ValueDef::Result(inst, _) => {
            moved.contains(inst) || func.layout.inst_block(inst).is_some_and(|block| !loops.is_in_loop(block, lp))
        }
        ValueDef::Param(block, _) => !loops.is_in_loop(block, lp),
        ValueDef::Union(..) => false,
    }
}
