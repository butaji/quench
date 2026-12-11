//! The lane's running state the VM holds (`LaneState`).

use super::*;

/// The lane's running state: its activation stack, the runs it parked and how its last run left.
#[quench_macros::test_visible]
pub struct LaneState {
    /// The lane stacks of the runs a nested lane run parked, outermost first (`Vm::nested_lane_run`).
    pub roots: Vec<crate::vm::engine_types::ParkedLane>,
    /// Empty lane stacks a nested run returned, which the next one starts over
    /// (`Vm::nested_lane_run`): a fresh stack reserves its whole value and activation room and
    /// starts with no call target resolved.
    pub spare_stacks: Vec<crate::vm::pinned::Pinned<crate::vm::engine_types::LaneStack>>,
    /// Whether any compiled tier may run under this execution mode and memory policy, decided at
    /// the first lane run after either changes (`Vm::lane_tiers_run`): none until then.
    pub tiers_run: Option<bool>,
    /// Whether the lane's rows may trust every activation's `this` as a direct object
    /// (`dispatch_fast::note_lane_this`): 1 trusted from the start (every tier checks the `this` it binds
    /// once, `CallFrame::call_this_bound`, and the lane each frame it takes over), 2 retired for good.
    pub this_trust: std::cell::Cell<u8>,
    /// How the last lane run left its activation, for the code it exits to to take (`LaneCompletion`).
    pub completion: LaneCompletion,
    /// Where a lane body's native `throw` raised the error in `lane_completion`
    /// (`compiled::raise_site`), which the lane gives it as its source location once it
    /// escapes the native frames (`dispatch_fast::raised_exit_in_lane`).
    pub raise_site: u64,
    /// A lane native call running with its activations still frameless
    /// (`Native::runs_beside_activations`), which the first observer of the frame stack makes
    /// frames (`materialize_deferred_lane`).
    pub deferred: Option<crate::vm::engine_types::DeferredLaneCall>,
    /// The scope `VarOwner::Window` names, read by `Vm::running_owner` while `lane_deferred` stands.
    pub running_window: Option<crate::vm::engine_types::WindowScope>,
    /// The native a lane call is running from its caller's frame (`dispatch_fast::call_native_in_lane`),
    /// whose calls of JavaScript run frameless in that lane (`Vm::native_callback_in_lane`).
    pub native: Option<crate::vm::engine_types::LaneNativeCall>,
}

impl LaneState {
    /// The state of a VM just made.
    pub(super) fn new() -> Self {
        Self {
            roots: Vec::new(),
            spare_stacks: Vec::new(),
            tiers_run: None,
            this_trust: std::cell::Cell::new(1),
            completion: LaneCompletion::None,
            raise_site: 0,
            deferred: None,
            running_window: None,
            native: None,
        }
    }
}
