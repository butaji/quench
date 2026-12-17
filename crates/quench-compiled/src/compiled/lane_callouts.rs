//! The lane body's callouts: the out-of-line helpers generated code calls for an instruction it does not run natively, each the rule the lane's handlers run. Every helper here is named in the lane helper table (`lane_helpers`).

use super::*;

/// A lane body's callout. Every unsupported instruction and failed guard leaves native
/// code here, with nothing of that instruction done; the lane executes it next.
pub(super) unsafe extern "C" fn method_exit_in_lane(
    _context: u64,
    pc: u64,
    result: u64,
    _unused: u64,
) -> i64 {
    // SAFETY: the body passes the entry's result word, which `run_lane_method` owns.
    unsafe { (result as *mut u64).write(pc) };
    i64::from(NATIVE_JS_STOPPED)
}

/// The word naming the record a lane body's `throw` raised at: its function above the record.
pub fn raise_site(function: u32, record: u32) -> u64 {
    u64::from(function) << u32::BITS | u64::from(record)
}

/// The function and record `raise_site` names.
pub fn raise_site_parts(site: u64) -> (u32, u32) {
    ((site >> u32::BITS) as u32, site as u32)
}

/// Retires the running lane's array storage proofs (`retire_array_storage_proofs`), which a
/// native `pop` calls once it has shortened an array, as a heap change does.
/// The return of an emitted call whose native header a nested entry to emitted code spilled
/// (`LaneStack::spill_plain`): the header is the innermost record now, and pops as one.
pub(super) unsafe extern "C" fn pop_observed_header_in_lane(vm: u64, _residual: u64) -> u64 {
    // SAFETY: as `field_get_in_lane`.
    let vm = unsafe { &mut *(vm as *mut Vm) };
    // The run pops the native frame its own direct call pushed, back to the depth it was bound
    // at: the bound its pushes check (an absolute cap, `stack_entry_in_lane`) still holds, so
    // the pop keeps it rather than refusing every later direct call of the run to the helper row.
    let bound = vm.lane_stack.headers.plain_depth_limit.get();
    crate::compiled::lane_interface::lane_stack_pop_observed_header(&mut vm.lane_stack);
    vm.lane_stack.headers.plain_depth_limit.set(bound);
    0
}
