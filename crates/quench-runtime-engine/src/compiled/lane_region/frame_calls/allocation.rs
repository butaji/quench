//! The slow path of an allocation template: the allocator call, when the bump record fails.

use super::*;

/// Emits the allocator call of the slow path `(slow, joined)`: the allocator takes the payload after
/// the VM and residual (`compiled_new_object`, `new_array_in_lane`), as `allocate` passes it.
pub(super) fn allocate_slow(
    frame: &mut EmitFrame<'_>,
    stage: &mut Emit<'_, '_>,
    helper: LaneHelper,
    arguments: &[ir::Value],
    (slow, joined): (ir::Block, ir::Block),
) {
    let payload = frame.payload;
    stage.builder.switch_to_block(slow);
    stage.builder.seal_block(slow);
    let address = frame.helpers.target(&mut stage.builder, helper);
    let value = emit_lane_helper_call(
        stage.builder,
        payload,
        address,
        &[&[payload], arguments].concat(),
    );
    stage.goto(joined, &[value]);
}
