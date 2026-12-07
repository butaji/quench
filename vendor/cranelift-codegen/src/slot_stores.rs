//! QUENCH: dead stores to unread stack slots. Once the egraph has forwarded each store to the loads it
//! reaches, a scalar-replaced object's slot is often only written: nothing loads it, its address goes
//! nowhere but the address operand of stores, and no stack map lists it, so no collector reads it either.
//! Every store to such a slot is dead, and Cranelift's elaboration keeps stores, so they go here.
use crate::ir::{self, InstructionData, StackSlot};
use crate::entity::SecondaryMap;
use alloc::vec::Vec;

/// Removes from `func` every store to an explicit slot that is never read (module docs).
pub fn run(func: &mut ir::Function) {
    let mut address_of: SecondaryMap<ir::Value, Option<StackSlot>> = SecondaryMap::new();
    let mut read: SecondaryMap<StackSlot, bool> = SecondaryMap::new();
    let insts: Vec<ir::Inst> = func.layout.blocks().flat_map(|block| func.layout.block_insts(block)).collect();
    for &inst in &insts {
        if let InstructionData::StackAddr { stack_slot, .. } = func.dfg.insts[inst] {
            address_of[func.dfg.first_result(inst)] = Some(stack_slot);
        }
        for entry in func.dfg.user_stack_map_entries(inst).into_iter().flatten() {
            read[entry.slot] = true;
        }
    }
    let mut stores = Vec::new();
    for &inst in &insts {
        let stored_to = match func.dfg.insts[inst] {
            InstructionData::Store { args: [_, address], .. } => address_of[address],
            _ => None,
        };
        // A slot's address read by anything but a store's address operand escapes: it may be read through.
        let escaping: Vec<ir::Value> = match func.dfg.insts[inst] {
            InstructionData::Store { args: [value, _], .. } => alloc::vec![value],
            _ => func.dfg.inst_values(inst).collect(),
        };
        for value in escaping {
            if let Some(slot) = address_of[value] {
                read[slot] = true;
            }
        }
        if let Some(slot) = stored_to {
            stores.push((inst, slot));
        }
    }
    for (inst, slot) in stores {
        if !read[slot] {
            func.layout.remove_inst(inst);
        }
    }
}
