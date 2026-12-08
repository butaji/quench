//! The activation a lane body's call pushes for its target: the form the activation row chooses
//! (`activation_form`), the push of it (`body_activate_in_lane`) and the warming of a constructor it enters.
use super::*;
use quench_runtime::staged::Concrete;
use quench_runtime::staged::call_activation::step_activation_of;
use crate::dispatch_fast::body_forms::Gathered;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::staged::call_body::CallActivation;

/// How the lane activates a call of `target` passed `argc` values, the activation row's three
/// exclusive conditions (`staged::call_body::activation`): its registers alone (`plain`), as
/// `LanePlainActivation`; by the keeping form (`keeping`) where it keeps or gathers values or is passed
/// more than it has parameters; by the environment form (`environment`, a window holding its
/// environment and locals). A frame or a settling entry takes the lane's own call, which is
/// `None`, where none holds. The one chooser of the lane's own calls and of a body's: the interpreter's
/// `script_call_full_miss` reads `is_some` for its activation test, where a target that forwards or
/// is an environment is already routed away.
#[inline]
pub(crate) fn activation_form(
    target: &ScriptCallTarget,
    argc: u16,
) -> Option<CallActivation<bool>> {
    let fixed = argc <= target.params.min(FIXED_ARGUMENT_COPIES);
    let form = quench_runtime::staged::call_body::concrete_activation(
        target.entry.activates(),
        target.forwards(),
        fixed,
        matches!(target.entry, CallEntry::Environment),
    );
    (form.plain || form.keeping || form.environment).then_some(form)
}

/// The activation of `target` a lane body's call (`constructs`: `new`) makes, run by the target's
/// own body where it has one (`body_run_in_lane`). It is pushed by the form the activation row chose
/// (`how`, `activation_form`: `staged::call_body::activation`), consumed here, each form's
/// words its push's: `push_plain` (`BodyCall::push_plain`), `activate_keeping_in_lane`,
/// `LaneEnvironmentCall`; a form that routes the call to the general path is the helper's
/// miss.
pub(super) fn body_activate_in_lane(
    cx: *mut LaneContext,
    call: &BodyCall,
    target: &ScriptCallTarget,
    this: Value,
    constructs: bool,
    how: CallActivation<bool>,
) -> u64 {
    if record_late_call(cx, call.ip, target, call.argc()) {
        return miss(unsafe { vm(cx) }, Miss::Callee);
    }
    let pushed = if how.plain {
        call.push_plain(cx, target, this, constructs)
    } else {
        match activate_form_in_lane(cx, call, target, this, constructs, how) {
            Some(pushed) => pushed,
            None => return miss(unsafe { vm(cx) }, Miss::NoActivationRoom),
        }
    };
    // SAFETY: the push made `cx.base` the callee's window.
    let start = unsafe { (*cx).base };
    warm_callee_in_lane(cx, target, constructs);
    // The callee's activation is pending, nothing nests under this body (tiering-model 2.4,
    // `architecture/bjit-trampoline.md`). The lane driver enters it at the record an interpreted call
    // continues at (`pushed.1`, the tier prologue of a plain call), so its body runs from the driver; a
    // loop region's leave continues at the callee's records (`start`). A construction's frame returns as
    // an interpreted `new`'s does: its completion applies the construct rule.
    let status = left_at(cx, start, Value::UNDEFINED);
    unsafe { (*cx).callee.callee_entry = pushed.1 };
    status
}

/// Warms the callee a body's call leaves for toward its own body (`specialize_in_lane`), so the call stops leaving.
/// A plain callee with no body that still warms (a declined one stays declined) counts the call as an entry, which the
/// lane's plain-window path did not, and specializes at once once warmed (`warmed_in_lane`): a native caller wants its
/// body whatever its length (`LaneView::note_native_caller`), and uncounted, a polymorphic site's callees never compiled.
/// A constructor, which only `new` sites reach, counts the construction as its warming. A callee with a body it has not
/// respecialized is left as it is.
fn warm_callee_in_lane(cx: *mut LaneContext, target: &ScriptCallTarget, constructs: bool) {
    // SAFETY: the program's views outlive the lane run.
    let Some(own) = unsafe { &*(*cx).views }
        .get(target.function as usize)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)
    else {
        return;
    };
    let respecializes = own.respecializes();
    if respecializes || (own.body_view_in_lane().is_none() && (constructs || own.warming())) {
        // A plain callee counts the entry, and specializes at once only warmed: compiled on its first native
        // call, it held no interpreter feedback and left its body (richards' b-jit rose 23.1M -> 24.4M Ir/run).
        let now = respecializes || (!constructs && own.warmed_in_lane());
        specialize_in_lane(cx, own, target.function, now, &[], None);
    }
}

/// `body_activate_in_lane`'s keeping and environment forms, outlined so that the plain form, which every
/// helper call of a body's ordinary call makes, keeps a small frame: the activation's registers, or `None`
/// where the form's room refused it.
#[inline(never)]
fn activate_form_in_lane(
    cx: *mut LaneContext,
    call: &BodyCall,
    target: &ScriptCallTarget,
    this: Value,
    constructs: bool,
    how: CallActivation<bool>,
) -> Option<(Registers, Ip)> {
    if how.keeping {
        return kept_entry_in_lane(cx, call, target, this, constructs);
    }
    debug_assert!(
        how.environment,
        "activation_form admits one of the three forms"
    );
    // SAFETY: the call's values are registers of the running function.
    let values = unsafe { call.values() };
    step_activation_of(&mut Concrete::new(std::ptr::null()), &mut LaneEnvironmentCall { cx, r: call.registers, ip: call.ip, target, passed: &values, this, constructs }, ())
    .ok()
}

/// The keeping form of `activate_form_in_lane`: the activation the lane's own call makes where values are kept
/// or gathered, the list's values gathered into a buffer that outlives it.
fn kept_entry_in_lane(
    cx: *mut LaneContext,
    call: &BodyCall,
    target: &ScriptCallTarget,
    this: Value,
    constructs: bool,
) -> Option<(Registers, Ip)> {
    let mut gathered = Gathered::new();
    let arguments = call.kept(&mut gathered);
    activate_keeping_in_lane::<false>(
        cx,
        call.registers,
        call.ip,
        target,
        arguments,
        this,
        constructs,
        None,
    )
    .ok()
}
