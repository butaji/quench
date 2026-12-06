//! What each function's code states that the analysis reads per instruction (`Index`), fixed once the code is, and the
//! object literal sites of a body (`literals`, `is_literal`).
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{ConstructArguments, ImmediateLayout, WideInstruction};
use quench_runtime::staged::meaning_residual::{
    is_argument_get_opcode, is_arguments_length_opcode, is_forwarding_call_opcode,
    is_make_closure_opcode,
};
use quench_runtime::staged::{Allocation, InlineEmpty};

/// What one function's code states that the analysis reads per instruction: fixed once the code is, so computed once.
#[derive(Clone)]
pub(super) struct Index {
    /// The captures the code reads or writes (`heap::captures`).
    pub(super) captures: Vec<(u16, u16)>,
    /// The fields of `this` the code reads or writes by name (`heap::this_fields`), sorted.
    pub(super) this_fields: Vec<u32>,
    /// Per pc, whether control lands there other than by falling through (`landed`).
    pub(super) landed: BitSet,
    /// Whether the code reads its arguments (`reads_arguments`).
    pub(super) reads_arguments: bool,
    /// The closures the code makes, by function index (`MakeClosure`'s immediate).
    pub(super) made: Vec<u32>,
    /// Per pc, whether it reads a field of `this` before anything may write it (`fresh_this::reads`).
    pub(super) fresh_this: BitSet,
}

impl Index {
    pub(super) fn of(code: &[WideInstruction]) -> Self {
        let landed = landed(code);
        Self {
            captures: super::super::heap::captures(code),
            this_fields: super::super::heap::this_fields(code),
            fresh_this: super::super::fresh_this::reads(code, &landed),
            landed,
            reads_arguments: reads_arguments(code),
            made: code
                .iter()
                .filter(|instruction| is_make_closure_opcode(**instruction))
                .map(|instruction| instruction.imm())
                .collect(),
        }
    }
}

/// Whether `code` reads its arguments (`ArgumentsLength`, `ArgumentGet`, a call that forwards them), so its count is a
/// fact of each copy.
fn reads_arguments(code: &[WideInstruction]) -> bool {
    code.iter().any(|instruction| {
        is_arguments_length_opcode(*instruction)
            || is_argument_get_opcode(*instruction)
            || is_forwarding_call_opcode(*instruction)
    })
}

/// Per pc of `code` (and the pc past its end), whether some edge other than a fall-through lands there.
pub(super) fn landed(code: &[WideInstruction]) -> BitSet {
    let mut landed = BitSet::new(code.len() + 1);
    for (from, instruction) in code.iter().enumerate() {
        quench_runtime::bytecode::for_each_instruction_successor(from, *instruction, |to| {
            if to != from + 1 {
                landed.checked_insert(to);
            }
        });
    }
    landed
}

/// Whether `instruction` makes an object literal: an object literal, or a construction of no arguments, which is one
/// where it constructs the intrinsic `Object` (`heap::construct`).
pub(in crate::aot::residual) fn is_literal(instruction: WideInstruction) -> bool {
    if instruction.op().immediate_layout() == ImmediateLayout::ConstructCountAndFlags
        && matches!(instruction.construct_arguments(), ConstructArguments::Registers(window) if window.count == 0)
    {
        return true;
    }
    let Some((_, allocation)) = Allocation::decode(instruction, &[]) else {
        return false;
    };
    allocation.inline_empty() == Some(InlineEmpty::Object)
        || matches!(
            allocation,
            Allocation::ObjectPair { .. } | Allocation::ObjectLiteral { .. }
        )
}

/// The site (function, pc) of each object literal of `code`, in program order (`is_literal`).
pub(super) fn literals(code: &[Vec<WideInstruction>]) -> Vec<(u32, u32)> {
    code.iter()
        .enumerate()
        .flat_map(|(function, code)| {
            code.iter()
                .enumerate()
                .filter_map(move |(pc, instruction)| {
                    is_literal(*instruction).then_some((function as u32, pc as u32))
                })
        })
        .collect()
}
