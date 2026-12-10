//! Quench: stack slots whose address only loads and stores become SSA values.
//!
//! A frame object (an allocation that dies with its activation) is a stack slot; once its
//! constructor is inlined, its address feeds nothing but loads and stores at constant offsets.
//! Cranelift forwards a store to a later load in one block (`alias_analysis`) but keeps every
//! location that a loop carries in memory. Each such location here becomes a variable of the
//! one type it is accessed at: pruned SSA (Cytron et al., TOPLAS 1991), with block parameters
//! at the iterated dominance frontier of its stores where it is live. A function with an edge
//! that cannot take arguments by position (a jump table, an exception table) is left alone.
use crate::dominator_tree::DominatorTree;
use crate::flowgraph::ControlFlowGraph;
use crate::ir::{
    Block, Function, Inst, InstBuilder, InstructionData, Opcode, StackSlot, StackSlotKind, Type,
    Value, types,
};
use crate::cursor::{Cursor, FuncCursor};
use alloc::vec::Vec;
use cranelift_entity::{EntityRef, SecondaryMap};

/// A promoted location: its slot, its offset in the slot and the one type it holds.
#[derive(Clone, Copy, PartialEq)]
struct Location {
    slot: StackSlot,
    offset: i64,
    ty: Type,
}

/// What an instruction does to a promoted location.
#[derive(Clone, Copy)]
enum Access {
    Load(usize),
    Store(usize, Value),
}

/// The locations and, per instruction, the access each makes; `None` where no slot promotes.
struct Plan {
    locations: Vec<Location>,
    accesses: SecondaryMap<Inst, Option<Access>>,
}

/// The address a `stack_addr` gives: its slot and offset.
fn slot_address(f: &Function, value: Value) -> Option<(StackSlot, i64)> {
    let inst = f.dfg.value_def(f.dfg.resolve_aliases(value)).inst()?;
    match f.dfg.insts[inst] {
        InstructionData::StackAddr { opcode: Opcode::StackAddr, stack_slot, offset } => {
            Some((stack_slot, i64::from(offset)))
        }
        _ => None,
    }
}

/// Whether `ty` is a scalar a variable holds: an integer or a float.
fn promotable(ty: Type) -> bool {
    (ty.is_int() && ty.bits() <= 64) || ty == types::F32 || ty == types::F64
}

impl Plan {
    fn find(f: &Function) -> Option<Self> {
        let mut excluded = SecondaryMap::<StackSlot, bool>::with_capacity(f.sized_stack_slots.len());
        for (slot, data) in f.sized_stack_slots.iter() {
            excluded[slot] = data.kind != StackSlotKind::ExplicitSlot;
        }
        let mut found: Vec<(Inst, Location, Option<Value>)> = Vec::new();
        for block in f.layout.blocks() {
            for inst in f.layout.block_insts(block) {
                if matches!(f.dfg.insts[inst].opcode(), Opcode::BrTable | Opcode::TryCall | Opcode::TryCallIndirect) {
                    return None;
                }
                Self::scan(f, inst, &mut excluded, &mut found);
            }
        }
        let mut locations: Vec<Location> = Vec::new();
        for (_, location, _) in &found {
            if !excluded[location.slot] && !locations.contains(location) {
                locations.push(*location);
            }
        }
        exclude_overlaps(&locations, &mut excluded);
        locations.retain(|location| !excluded[location.slot]);
        let mut accesses = SecondaryMap::with_capacity(f.dfg.num_insts());
        for (inst, location, stored) in found {
            let Some(index) = locations.iter().position(|known| *known == location) else { continue };
            accesses[inst] = Some(match stored {
                Some(value) => Access::Store(index, value),
                None => Access::Load(index),
            });
        }
        (!locations.is_empty()).then_some(Self { locations, accesses })
    }

    /// Records `inst`'s access of a slot, or excludes every slot it uses otherwise.
    fn scan(
        f: &Function,
        inst: Inst,
        excluded: &mut SecondaryMap<StackSlot, bool>,
        found: &mut Vec<(Inst, Location, Option<Value>)>,
    ) {
        let data = &f.dfg.insts[inst];
        let (address, stored) = match *data {
            InstructionData::Load { opcode: Opcode::Load, arg, offset, .. } => {
                ((arg, i64::from(offset)), None)
            }
            InstructionData::Store { opcode: Opcode::Store, args: [value, address], offset, .. } => {
                if let Some((slot, _)) = slot_address(f, value) {
                    excluded[slot] = true;
                }
                ((address, i64::from(offset)), Some(value))
            }
            InstructionData::StackAddr { opcode: Opcode::StackAddr, .. } => return,
            _ => {
                for value in f.dfg.inst_values(inst) {
                    if let Some((slot, _)) = slot_address(f, value) {
                        excluded[slot] = true;
                    }
                }
                return;
            }
        };
        let Some((slot, base)) = slot_address(f, address.0) else { return };
        let ty = match stored {
            Some(value) => f.dfg.value_type(value),
            None => f.dfg.value_type(f.dfg.first_result(inst)),
        };
        if !promotable(ty) {
            excluded[slot] = true;
            return;
        }
        found.push((inst, Location { slot, offset: base + address.1, ty }, stored));
    }

}

/// Excludes each slot two of whose locations share bytes (a type change at one offset also does).
fn exclude_overlaps(locations: &[Location], excluded: &mut SecondaryMap<StackSlot, bool>) {
    let bytes = |location: &Location| location.offset..location.offset + i64::from(location.ty.bytes());
    for (index, a) in locations.iter().enumerate() {
        for b in &locations[index + 1..] {
            if a.slot == b.slot && bytes(a).start < bytes(b).end && bytes(b).start < bytes(a).end {
                excluded[a.slot] = true;
            }
        }
    }
}

/// Promotes every slot `Plan::find` admits; whether any changed.
pub(crate) fn run(f: &mut Function, cfg: &ControlFlowGraph, dom: &DominatorTree) -> bool {
    // A branch to the entry would need a parameter its signature does not have.
    let entry = f.layout.entry_block();
    if entry.is_none_or(|entry| cfg.pred_iter(entry).next().is_some()) {
        return false;
    }
    let Some(plan) = Plan::find(f) else { return false };
    let count = plan.locations.len();
    let blocks: Vec<Block> = dom.cfg_rpo().copied().collect();
    let (stores, upward) = local_facts(f, &plan, &blocks, count);
    let live_in = liveness(cfg, &blocks, &stores, &upward, count);
    let phis = place(f, cfg, dom, &plan, &blocks, (&stores, &live_in));
    rename(f, dom, &plan, &blocks, &phis);
    f.dfg.resolve_all_aliases();
    true
}

/// Per block, which locations it stores and which it loads before storing.
fn local_facts(
    f: &Function,
    plan: &Plan,
    blocks: &[Block],
    count: usize,
) -> (SecondaryMap<Block, Vec<bool>>, SecondaryMap<Block, Vec<bool>>) {
    let mut stores = SecondaryMap::with_default(Vec::new());
    let mut upward = SecondaryMap::with_default(Vec::new());
    for &block in blocks {
        let (mut stored, mut used) = (alloc::vec![false; count], alloc::vec![false; count]);
        for inst in f.layout.block_insts(block) {
            match plan.accesses[inst] {
                Some(Access::Load(location)) if !stored[location] => used[location] = true,
                Some(Access::Store(location, _)) => stored[location] = true,
                _ => {}
            }
        }
        stores[block] = stored;
        upward[block] = used;
    }
    (stores, upward)
}

/// The locations live into each block: loaded on some path before a store.
fn liveness(
    cfg: &ControlFlowGraph,
    blocks: &[Block],
    stores: &SecondaryMap<Block, Vec<bool>>,
    upward: &SecondaryMap<Block, Vec<bool>>,
    count: usize,
) -> SecondaryMap<Block, Vec<bool>> {
    let mut live_in: SecondaryMap<Block, Vec<bool>> = SecondaryMap::with_default(alloc::vec![false; count]);
    let mut changed = true;
    while changed {
        changed = false;
        for &block in blocks.iter().rev() {
            for location in 0..count {
                let live = upward[block][location]
                    || (!stores[block][location] && cfg.succ_iter(block).any(|succ| live_in[succ][location]));
                if live && !live_in[block][location] {
                    live_in[block][location] = true;
                    changed = true;
                }
            }
        }
    }
    live_in
}

/// The block parameter each location takes at each block of its iterated dominance frontier
/// where it is live.
fn place(
    f: &mut Function,
    cfg: &ControlFlowGraph,
    dom: &DominatorTree,
    plan: &Plan,
    blocks: &[Block],
    (stores, live_in): (&SecondaryMap<Block, Vec<bool>>, &SecondaryMap<Block, Vec<bool>>),
) -> SecondaryMap<Block, Vec<Option<Value>>> {
    let count = plan.locations.len();
    let mut frontier: SecondaryMap<Block, Vec<Block>> = SecondaryMap::with_default(Vec::new());
    for &block in blocks {
        let preds: Vec<Block> = cfg.pred_iter(block).map(|pred| pred.block).collect();
        if preds.len() < 2 {
            continue;
        }
        for mut runner in preds {
            while dom.is_reachable(runner) && Some(runner) != dom.idom(block) {
                if !frontier[runner].contains(&block) {
                    frontier[runner].push(block);
                }
                let Some(up) = dom.idom(runner) else { break };
                runner = up;
            }
        }
    }
    let mut phis: SecondaryMap<Block, Vec<Option<Value>>> = SecondaryMap::with_default(alloc::vec![None; count]);
    for (location, &Location { ty, .. }) in plan.locations.iter().enumerate() {
        let mut work: Vec<Block> = blocks.iter().copied().filter(|&block| stores[block][location]).collect();
        while let Some(block) = work.pop() {
            for &join in &frontier[block] {
                if phis[join][location].is_none() && live_in[join][location] {
                    phis[join][location] = Some(f.dfg.append_block_param(join, ty));
                    work.push(join);
                }
            }
        }
    }
    phis
}

/// Replaces each load by the value reaching it and drops the stores, passing each location's
/// value on the edges into the blocks that take it as a parameter.
fn rename(
    f: &mut Function,
    dom: &DominatorTree,
    plan: &Plan,
    blocks: &[Block],
    phis: &SecondaryMap<Block, Vec<Option<Value>>>,
) {
    let count = plan.locations.len();
    let entry = blocks[0];
    let mut pos = FuncCursor::new(f).at_first_insertion_point(entry);
    let initial: Vec<Value> = plan
        .locations
        .iter()
        .map(|location| match location.ty {
            types::F32 => pos.ins().f32const(0.0),
            types::F64 => pos.ins().f64const(0.0),
            ty => pos.ins().iconst(ty, 0),
        })
        .collect();
    let mut at_end: SecondaryMap<Block, Vec<Value>> = SecondaryMap::with_default(Vec::new());
    for &block in blocks {
        let mut current = match dom.idom(block) {
            Some(up) => at_end[up].clone(),
            None => initial.clone(),
        };
        for location in 0..count {
            if let Some(param) = phis[block][location] {
                current[location] = param;
            }
        }
        for inst in f.layout.block_insts(block).collect::<Vec<_>>() {
            match plan.accesses[inst] {
                Some(Access::Load(location)) => {
                    let result = f.dfg.first_result(inst);
                    f.layout.remove_inst(inst);
                    f.dfg.clear_results(inst);
                    f.dfg.change_to_alias(result, current[location]);
                }
                Some(Access::Store(location, value)) => {
                    current[location] = f.dfg.resolve_aliases(value);
                    f.layout.remove_inst(inst);
                }
                None => {}
            }
        }
        if let Some(last) = f.layout.last_inst(block) {
            let dfg = &mut f.stencil.dfg;
            for target in dfg.insts[last].branch_destination_mut(&mut dfg.jump_tables, &mut dfg.exception_tables) {
                let destination = target.block(&dfg.value_lists);
                for location in 0..count {
                    if phis[destination][location].is_some() {
                        target.append_argument(current[location], &mut dfg.value_lists);
                    }
                }
            }
        }
        at_end[block] = current;
    }
}
