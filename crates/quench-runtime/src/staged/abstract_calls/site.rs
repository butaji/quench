//! Bind a call site once, before its arguments and effects are specialized.
use super::{Abstract, AbstractFrame, Call, Effect, Invocation, Made, Passed, Register, Slot};
use crate::staged::program_set::ProgramSet;
use crate::staged::{Callee, Receiver, abstract_objects::undefined};

impl Call {
    /// The fresh view a construction of a typed-array view constructor makes. Its source's constants are
    /// typed under the files that hold them (`ProgramSet::constant_at`).
    pub(super) fn view(
        &self,
        stage: &mut Abstract,
        set: &ProgramSet<'_>,
        site: &Invocation,
        array: Option<Register>,
        passed: &Passed,
    ) -> Option<(Effect, Slot)> {
        if self.this.is_some() || array.is_some() || site.forwards {
            return None;
        }
        stage.new_view(set, self.at, self.callee, &passed.listed)
    }

    /// A native can invoke the callback repeatedly at one bytecode PC.
    pub(super) fn callback(self, callee: Slot, this: Slot) -> Self {
        Self {
            callee,
            known: None,
            this: Some(this),
            entry_edge: None,
            ..self
        }
    }

    pub(super) fn at(
        stage: &mut Abstract,
        (caller, frame): (u32, &AbstractFrame),
        site: &Invocation,
    ) -> Self {
        let this = (site.receiver != Receiver::Allocated)
            .then(|| receiver_slot(stage, frame, site.receiver));
        let (callee, known) = target(stage, frame, site.callee, this);
        Self {
            caller,
            at: frame.at,
            // Subscribe to the caller's uniqueness proof so a second edge
            // also invalidates every downstream single-call assumption.
            entry_edge: stage.allocated_once(frame.at.0, frame.at.1).then_some((caller, frame.at.1)),
            callee,
            known,
            this,
            stored: stage.call_bindings(caller, callee, &frame.stored),
        }
    }
}

/// Resolve a method against the same receiver the call will pass.
fn target(
    stage: &mut Abstract,
    frame: &AbstractFrame,
    callee: Callee,
    this: Option<Slot>,
) -> (Slot, Option<u32>) {
    match callee {
        Callee::Register(r) => (frame.slot(r), None),
        Callee::Method { atom, .. } => (
            stage.read_field(this.unwrap_or(Slot::ANY), atom, &frame.stored),
            None,
        ),
        Callee::Known(id) => (Slot::ANY, Some(u32::from(id))),
    }
}

/// The receiver a call binds as `this`: a register's value, the activation's `this` or the field
/// of it a path reads, `undefined`; any value otherwise.
fn receiver_slot(stage: &mut Abstract, frame: &AbstractFrame, receiver: Receiver) -> Slot {
    match receiver {
        Receiver::Register(register) => frame.slot(register),
        Receiver::This { path: None } => frame.this,
        Receiver::This {
            path: Some((atom, _)),
        } => stage.read_field(frame.this, atom, &frame.stored),
        Receiver::Undefined => undefined(),
        Receiver::Allocated { .. } | Receiver::Base { .. } => Slot::ANY,
    }
}

pub(super) fn constructed_effect(
    stage: &Abstract,
    site: &Invocation,
    array: Option<Register>,
    effect: Effect,
    result: Slot,
) -> Effect {
    time_record(stage, site, array, &effect, result)
        .or_else(|| fresh_error(stage, &effect, result))
        .or_else(|| fresh_elements(stage, &effect, result))
        .unwrap_or(effect)
}

/// A `Date` constructed with no arguments at an allocated receiver is a time record.
fn time_record(
    stage: &Abstract,
    site: &Invocation,
    array: Option<Register>,
    effect: &Effect,
    result: Slot,
) -> Option<Effect> {
    let constructed = site.receiver == Receiver::Allocated
        && !site.forwards
        && array.is_none()
        && site.arguments.count() == 0
        && stage.dates(result)
        && matches!(effect, Effect::Callee(slot) if stage.made(*slot) == Some(Made::Time));
    constructed.then_some(Effect::TimeRecord(result))
}

/// An Error record a construction makes is one fresh site, its message held at it (`Target::Allocated`).
fn fresh_error(stage: &Abstract, effect: &Effect, result: Slot) -> Option<Effect> {
    let made_error = matches!(effect, Effect::Callee(slot) if matches!(stage.made(*slot), Some(Made::Error(_))));
    if !made_error {
        return None;
    }
    let &[made] = stage.sites(result.value) else {
        return None;
    };
    stage.error_class(made).is_some().then_some(Effect::Allocated(made))
}

/// An array a construction makes with a dense length is one fresh site, its elements held at it.
fn fresh_elements(stage: &Abstract, effect: &Effect, result: Slot) -> Option<Effect> {
    let made_elements = matches!(effect, Effect::Callee(slot) if stage.made(*slot) == Some(Made::Elements));
    if !made_elements {
        return None;
    }
    let &[made] = stage.sites(result.value) else {
        return None;
    };
    stage.dense_at(made).is_some().then_some(Effect::Allocated(made))
}
