//! The `super(...)` construction of a derived constructor (`Effect::SuperCall`, from `Operation::SuperCall`). The parent
//! constructor runs with the frame's `this`, the record the derived constructor's `new` made, as its receiver, and the
//! construction answers that `this`. A parent that is a realm Error constructor tags `this` as an Error record of its
//! class instead (`Abstract::error_construction`). A parent the solve does not name is released, as any unknown callee.
use super::super::abstract_frame::{AbstractFrame, Effect, Slot};
use super::super::abstract_stage::Abstract;
use super::{Call, Passed, passed, script_call};
use crate::staged::{Frame, Invocation};
use crate::staged::abstract_program::Calls;
use crate::staged::error_class::ErrorClass;
use crate::staged::program_set::ProgramSet;
use crate::vm::native_rows::Made;

/// Realizes the `super(...)` call `site` of the running derived constructor `frame`, the body of function `caller`:
/// the effect the solve proves of it, and `this` as its result.
#[cold]
pub(in crate::staged) fn realize_super(
    (stage, calls): (&mut Abstract, &mut Calls),
    set: &ProgramSet<'_>,
    (caller, frame): (u32, &mut AbstractFrame),
    site: Invocation,
) -> Effect {
    let call = Call::at(stage, (caller, frame), &site);
    let passed = passed(stage, calls, set, (caller, frame), &site);
    stage.leak(passed.values().chain(call.this));
    let this = frame.this;
    let effect = match stage.made(call.callee) {
        Some(Made::Error(class)) => error_base(stage, this, class, &passed),
        _ => closure_parent((stage, calls), set, call, passed),
    };
    frame.write(stage, site.result, this.value, this.ty);
    effect
}

/// The parent is a realm Error constructor: `this` is tagged an Error record of `class` holding the call's message. The
/// effect names the one site it tags; a record the solve cannot tag as one site refuses the call.
fn error_base(stage: &mut Abstract, this: Slot, class: ErrorClass, passed: &Passed) -> Effect {
    let tagged = stage.error_construction(this, class, passed.at(0));
    match stage.sites(tagged.value) {
        &[site] if stage.error_class(site) == Some(class) => Effect::SuperError(site),
        _ => unknown_parent(),
    }
}

/// The parent is a closure the solve names: its one body is entered with `this` as receiver, and the effect names that
/// body where `Calls::resolve` gives one. Any other parent refuses the call; what it hands on is released by the call.
fn closure_parent(
    (stage, calls): (&mut Abstract, &mut Calls),
    set: &ProgramSet<'_>,
    mut call: Call,
    passed: Passed,
) -> Effect {
    let resolved = calls.resolve(
        stage,
        &mut call.known,
        call.callee,
        Some(crate::staged::abstract_program::CallEdge {
            at: call.at, arguments: &passed.listed, origin: None,
        }),
    );
    let effect = match resolved {
        Some(Effect::Direct(body)) => Effect::Super(body),
        _ => unknown_parent(),
    };
    script_call((stage, calls), set, call, passed);
    effect
}

/// The effect of a parent the solve does not name: its callee is read as a value no lowering enters, so it refuses.
fn unknown_parent() -> Effect {
    Effect::Callee(Slot::ANY)
}
