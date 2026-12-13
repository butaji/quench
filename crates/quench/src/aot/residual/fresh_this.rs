//! The reads of a constructor's `this` before anything may write it: the straight-line code at a body's entry that
//! only loads (`this`, constants, copies and named fields) runs no other code and stores nothing, so the object a
//! construction just made has no own field there yet. A read of a field of it is its prototype chain's (Prototype's
//! `Class.create`, whose class reads `this.initialize` while the prototype object holds one of its own).
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{FieldBase, FieldLookup, WideInstruction};
use quench_runtime::staged::meaning::performed;
use quench_runtime::staged::meaning_facts::{copied_register, read_field_lookup};
use quench_runtime::staged::meaning_residual::{
    is_get_field_opcode, is_load_const_opcode, is_load_this_opcode,
};

/// Per pc of `code`, whether it reads a named field of `this` before any instruction that may write `this` or run
/// other code: the entry's prefix of loads, which no edge but the fall-through lands in (`landed`).
pub(super) fn reads(code: &[WideInstruction], landed: &BitSet) -> BitSet {
    let mut fresh = BitSet::new(code.len());
    // The registers holding `this` (a register file is at most `u16::MAX` wide).
    let mut holders = BitSet::new(usize::from(u16::MAX) + 1);
    for (pc, instruction) in code.iter().enumerate() {
        if pc > 0 && landed.contains(pc) {
            break;
        }
        match load(*instruction, &mut holders) {
            Some(true) => {
                fresh.insert(pc);
            }
            Some(false) => {}
            None => break,
        }
    }
    fresh
}

/// One load of the entry's prefix, with the registers holding `this` after it (`holders`): whether it reads a field
/// of `this`; `None` for any instruction but a load, which ends the prefix.
fn load(instruction: WideInstruction, holders: &mut BitSet) -> Option<bool> {
    let held = |register: u16| holders.contains(usize::from(register));
    let (reads, holds) = match () {
        _ if is_get_field_opcode(instruction) => {
            let reads_this = |base: FieldBase| {
                base == FieldBase::THIS || base.register_index().is_some_and(held)
            };
            (
                matches!(read_field_lookup(performed(instruction).as_ref()), Some(FieldLookup::Atom { base, .. }) if reads_this(base)),
                false,
            )
        }
        _ if is_load_this_opcode(instruction) => (false, true),
        _ if let Some(source) = copied_register(performed(instruction).as_ref()) => {
            (false, held(source))
        }
        _ if is_load_const_opcode(instruction) => (false, false),
        _ => return None,
    };
    let defined = usize::from(instruction.result_register());
    if holds {
        holders.insert(defined);
    } else {
        holders.remove(defined);
    }
    Some(reads)
}
