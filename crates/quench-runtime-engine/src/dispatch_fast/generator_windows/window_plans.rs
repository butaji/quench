//! The window plans of a generator's windowed resume: how a suspended frame's window carries its
//! locals and environment (`WindowLocals`), the plan a resume runs under, kept on its record or
//! shared per function (`cached_window_plan`, `record_window_plan`).
use super::*;

/// How a resumed generator's window carries its locals (`FrameRecord::open_environment_window`):
/// its function's captured-slot mask and, for a frame that made its environment, the slot storage
/// of that environment.
#[derive(Clone, Copy)]
pub(crate) struct WindowLocals {
    pub(super) captured: u64,
    pub(super) own_slots: Option<*const usize>,
}

/// The collection epoch (the capture's remembered environment), program-store epoch (its
/// view) and environment, made or not, a `WindowPlan` holds under.
type PlanKey = (u64, u64, Value, bool);

const _: () = assert!(size_of::<Option<WindowPlan>>() <= 72);

#[quench_macros::ext(WindowPlanOps1)]
impl WindowPlan {
    fn new(
        key: PlanKey,
        view: *const LaneView,
        parent: Value,
        locals: Option<WindowLocals>,
        capture: *const usize,
        environment: bool,
    ) -> Self {
        let (collection_epoch, context_epoch, key_env, key_captured) = key;
        let WindowLocals {
            captured: locals_captured,
            own_slots,
        } = locals.unwrap_or(WindowLocals {
            captured: 0,
            own_slots: None,
        });
        Self {
            collection_epoch,
            context_epoch,
            key_env,
            view,
            parent,
            capture,
            locals_captured,
            own_slots: own_slots.unwrap_or(std::ptr::null()),
            key_captured,
            has_locals: locals.is_some(),
            has_own_slots: own_slots.is_some(),
            environment,
        }
    }

    /// Whether it was derived under `key`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn holds(&self, key: PlanKey) -> bool {
        (
            self.collection_epoch,
            self.context_epoch,
            self.key_env,
            self.key_captured,
        ) == key
    }

    /// How the window carries its locals, where it carries an environment.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn locals(&self) -> Option<WindowLocals> {
        self.has_locals.then_some(WindowLocals {
            captured: self.locals_captured,
            own_slots: self.has_own_slots.then_some(self.own_slots),
        })
    }
}

/// The key a window plan of `frame` holds under.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn plan_key(vm: &Vm, frame: &FrameRecord) -> PlanKey {
    (
        vm.heap_reads().collection_epoch(),
        vm.programs.context_epoch(),
        frame.env,
        frame.captured,
    )
}

/// `window_plan` of a suspended `frame`, of the active program: its record's own while it
/// holds, else the last one derived for its function under the same environment
/// (`LaneStack::last_window_plan`), else laid out as its function's plan says
/// (`Vm::window_layout`). Whether the record needs it stored (`store_window_plan`): only a
/// plan it does not hold already.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn cached_window_plan(
    vm: &mut Vm,
    code: &ResidualProgram,
    frame: &FrameRecord,
) -> Option<(WindowPlan, bool)> {
    let key = plan_key(vm, frame);
    if let Some(plan) = frame.window_plan.filter(|plan| plan.holds(key)) {
        return Some((plan, false));
    }
    shared_window_plan(vm, code, frame, key).map(|plan| (plan, true))
}

/// The plan a windowed resume of `frame` runs under, kept on its record: the record's own while
/// its key holds, else the one `cached_window_plan` finds or derives, stored there first, so a
/// resume reads the fields it needs in place and copies no plan. `None`, before any effect, where
/// the function has no view or environment layout.
///
/// # Safety
/// The owner keeps `frame` boxed, and nothing else accesses it, while the reference lives.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) unsafe fn record_window_plan<'a>(
    vm: &mut Vm,
    code: &ResidualProgram,
    frame: *mut FrameRecord,
) -> Option<&'a WindowPlan> {
    // SAFETY: as the caller guarantees.
    let record = unsafe { &mut *frame };
    let key = plan_key(vm, record);
    if !matches!(&record.window_plan, Some(plan) if plan.holds(key)) {
        record.window_plan = Some(shared_window_plan(vm, code, record, key)?);
    }
    record.window_plan.as_ref()
}

/// `cached_window_plan` of a frame whose record holds no plan under `key`.
#[inline(never)]
fn shared_window_plan(
    vm: &mut Vm,
    code: &ResidualProgram,
    frame: &FrameRecord,
    key: PlanKey,
) -> Option<WindowPlan> {
    let shared = (vm.active.program, frame.function);
    let slot = frame.function as usize % SHARED_PLANS;
    if frame.program == vm.active.program
        && let Some((.., plan)) = vm.lane_stack.last_window_plan[slot]
            .filter(|(program, function, plan)| (*program, *function) == shared && plan.holds(key))
    {
        return Some(plan);
    }
    let environment = vm.window_layout(frame, code)?;
    let plan = window_plan(vm, code, frame, environment)?;
    if !frame.captured {
        vm.lane_stack.last_window_plan[slot] = Some((shared.0, shared.1, plan));
    }
    Some(plan)
}

/// Keeps `plan` on the record of `frame` when `cached_window_plan` derived it anew.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn store_window_plan(frame: *mut FrameRecord, (plan, fresh): (WindowPlan, bool)) {
    if fresh {
        // SAFETY: the owner keeps the frame boxed for the run.
        unsafe { (*frame).window_plan = Some(plan) };
    }
}
