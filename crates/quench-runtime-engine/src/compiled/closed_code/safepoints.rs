//! The safepoints of closed code (`replay_support::collector`): the calls that may collect and the words a
//! collection reads at them, Cranelift's user stack maps.
use cranelift_codegen::ir;
use cranelift_frontend::FunctionBuilder;
use quench_runtime::staged::region::Region;

/// Calls `callee`, a function that never collects (`collector`): the call is no safepoint, so no value is spilled
/// around it and it has no stack map.
pub fn quiet_call(
    builder: &mut FunctionBuilder<'_>,
    callee: ir::FuncRef,
    arguments: &[ir::Value],
) -> Vec<ir::Value> {
    let call = super::call_site(builder, callee, arguments);
    builder.declare_call_cannot_collect(call);
    builder.inst_results(call).to_vec()
}

/// Declares every word of type `pointer` that may hold a heap address a root at the function's safepoints: each one
/// live across a call that may collect is spilled to a frame slot the call's stack map names, so the collector reads
/// exactly the live words. A word the heap cannot have made (`never_heap`) is no root, so it stays in its register.
/// The spills and reloads are frame accesses (`Region::Frame`): untagged, each would be a fence to alias analysis,
/// and a loop that spills a root would reload every field it reads on each iteration.
pub fn declare_roots(builder: &mut FunctionBuilder<'_>, pointer: ir::Type) {
    builder.make_stack_map_alias_region(Box::new(|regions, _, _, _| {
        Some(regions.insert(ir::AliasRegionData {
            user_id: Region::Frame as u32,
            description: "Frame".into(),
        }))
    }));
    let words: Vec<ir::Value> = builder
        .func
        .dfg
        .values()
        .filter(|value| {
            let dfg = &builder.func.dfg;
            dfg.value_is_real(*value) && dfg.value_type(*value) == pointer && !never_heap(dfg, *value)
        })
        .collect();
    for word in words {
        builder.declare_value_needs_stack_map(word);
    }
}

/// Whether `value` is made by an instruction whose result is never a heap address: a constant or a static symbol (the
/// heap's addresses are known only at run time), a narrower integer widened, or an index scaled. A derived address
/// (`iadd` of a base) stays a root: the collector marks the object a word points into.
fn never_heap(dfg: &ir::DataFlowGraph, value: ir::Value) -> bool {
    let ir::ValueDef::Result(inst, _) = dfg.value_def(value) else {
        return false;
    };
    matches!(
        dfg.insts[inst].opcode(),
        ir::Opcode::Iconst
            | ir::Opcode::SymbolValue
            | ir::Opcode::FuncAddr
            | ir::Opcode::Uextend
            | ir::Opcode::Sextend
            | ir::Opcode::Ishl
            | ir::Opcode::Imul
    )
}
