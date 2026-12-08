//! The safepoints of closed code (`replay_support::collector`): the calls that may collect. A collection scans the
//! stack, so no word is spilled for it; a call that never collects is marked so (`quiet_call`).
use cranelift_codegen::ir;
use cranelift_frontend::FunctionBuilder;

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
