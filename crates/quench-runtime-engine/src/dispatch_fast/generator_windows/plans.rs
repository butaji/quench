//! The window plans of a generator's resume that are derived anew on a miss: the plan a windowed
//! resume lays out, and the environment its window runs under.
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;

/// The plan a windowed resume of `frame`, laid out with an environment window when
/// `environment`, runs under: its record's own while it still holds, else derived anew (the
/// caller stores it back on the record it resumes). `None`, before any effect, where the
/// function has no view or environment layout.
pub(crate) fn window_plan(
    vm: &mut Vm,
    code: &ResidualProgram,
    frame: &FrameRecord,
    environment: bool,
) -> Option<WindowPlan> {
    let (program, function, env, captured) =
        (frame.program, frame.function, frame.env, frame.captured);
    let key = (
        vm.heap_reads().collection_epoch(),
        vm.program_state.programs.context_epoch(),
        env,
        captured,
    );
    if let Some(plan) = frame.window_plan.filter(|plan| plan.holds(key)) {
        return Some(plan);
    }
    let view = vm.view_any_in_lane(program, function)?;
    let (parent, locals) = window_environments(vm, view, env, captured, environment)?;
    let capture = vm.target_capture(code, program, parent);
    Some(WindowPlan::new(
        key,
        view,
        parent,
        locals,
        capture,
        environment,
    ))
}

/// The environment a generator's closures and captures run under, and its window's locals when
/// `environment` (`Vm::window_layout`) says the window carries them: the frame's
/// `env` is its own environment once it made one (`captured`), whose parent the activation
/// runs under, else the closure's. `None`, before any effect, where `view` has no environment
/// window or the environment is no cell.
pub(crate) fn window_environments(
    vm: &Vm,
    view: *const LaneView,
    env: Value,
    captured: bool,
    environment: bool,
) -> Option<(Value, Option<WindowLocals>)> {
    let own = if captured {
        let Some(quench_runtime::tier_surface::EnvironmentRecord { parent, slots, .. }) =
            vm.heap_reads().environment(env)
        else {
            return None;
        };
        Some((*parent, std::ptr::from_ref(slots)))
    } else {
        None
    };
    let parent = own.map_or(env, |(parent, _)| parent);
    if !environment {
        return Some((parent, None));
    }
    // SAFETY: the program store keeps a derived view alive with its program.
    let layout = unsafe { &*view }.environment_window?;
    Some((
        parent,
        Some(WindowLocals {
            captured: layout.captured,
            own_slots: own.map(|(_, slots)| slots),
        }),
    ))
}
