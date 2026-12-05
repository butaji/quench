//! What each function's code states that the analysis reads per instruction (`Index`): its captures, the fields of
//! `this` it names, and where control lands, each computed once from the code (`landed` for the jump threading too).
use super::super::heap;
use super::*;

/// What one function's code states that the analysis reads per instruction: fixed once the code is, so computed once.
#[derive(Clone)]
pub(super) struct Index {
    /// The captures the code reads or writes (`heap::captures`).
    pub(super) captures: Vec<(u16, u16)>,
    /// The fields of `this` the code reads or writes by name (`heap::this_fields`), sorted.
    pub(super) this_fields: Vec<u32>,
    /// Per pc, whether control lands there other than by falling through (`landed`).
    pub(super) landed: quench_runtime::bitset::BitSet,
}

impl Index {
    pub(super) fn of(code: &[WideInstruction]) -> Self {
        Self {
            captures: heap::captures(code),
            this_fields: heap::this_fields(code),
            landed: landed(code),
        }
    }
}

/// Per pc of `code` (and the pc past its end), whether some edge other than a fall-through lands there.
pub(super) fn landed(code: &[WideInstruction]) -> quench_runtime::bitset::BitSet {
    let mut landed = quench_runtime::bitset::BitSet::new(code.len() + 1);
    for (from, instruction) in code.iter().enumerate() {
        quench_runtime::bytecode::for_each_instruction_successor(from, *instruction, |to| {
            if to != from + 1 {
                landed.checked_insert(to);
            }
        });
    }
    landed
}
