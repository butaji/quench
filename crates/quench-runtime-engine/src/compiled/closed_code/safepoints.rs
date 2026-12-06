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

/// Declares every word of type `pointer` a root at the function's safepoints: each one live across a call that may
/// collect is spilled to a frame slot the call's stack map names, so the collector reads exactly the live words.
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
            builder.func.dfg.value_is_real(*value) && builder.func.dfg.value_type(*value) == pointer
        })
        .collect();
    for word in words {
        builder.declare_value_needs_stack_map(word);
    }
}
