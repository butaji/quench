//! The cost model of the predicated diamonds: which instructions are total, and the speculation work each one costs.

use cranelift_codegen::{bitset::CompoundBitSet, entity::EntityRef, ir};

fn constant(function: &ir::Function, value: ir::Value) -> bool {
    let ir::ValueDef::Result(inst, _) = function.dfg.value_def(function.dfg.resolve_aliases(value))
    else {
        return false;
    };
    function.dfg.insts[inst].opcode() == ir::Opcode::Iconst
}

/// Resolve aliases before recording uses, including successor arguments. Rewrites
/// only reuse existing live operands; newly created results are charged below.
pub(super) struct Uses {
    live: CompoundBitSet,
    original_values: usize,
}

pub(super) fn used_values(function: &ir::Function) -> Uses {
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
pub(super) fn total_work(function: &ir::Function, used: &Uses, inst: ir::Inst) -> Option<usize> {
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
