//! The frame-local rows: the arguments, the environment slots, the for-in and enumeration state, and
//! the iterator cleanup stack. Each is one definition every tier runs, answered by the frame or
//! left to the VM's callout.
use crate::staged::CallKind;
use crate::staged::ArenaStage;
use super::super::environment::environment_slot;
use super::super::iteration::for_in_keyed_get;
use super::*;
use crate::Value;

/// A step over the running activation's locals the host makes by its binding rules
/// (`HostStepFrame::local_step`): an environment slot's load or store, the length or an element of its
/// `arguments` binding, and an iteration's clone of its environment.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LocalStep {
    /// The environment local `slot` (`LoadEnvLocal`).
    Load { slot: u16 },
    /// The store to the environment local `slot`, by the binding rules (a `with` scope, TDZ, a constant),
    /// `initialize` where it declares the binding (`StoreEnvLocal`).
    Store { slot: u16, initialize: bool },
    /// The length of the arguments binding in local `slot` (`ArgumentsLength`).
    ArgumentsLength { slot: u16 },
    /// The element at the index operand of the arguments binding in local `slot` (`ArgumentGet`).
    Argument { slot: u16 },
    /// The clone of the activation's environment by its clone plan `plan` (`CloneEnv`), which defines no
    /// register.
    Clone { plan: u32 },
    /// The read of local `slot` by the binding rules (its dead zone raises), wherever the activation keeps
    /// it (`LoadLocal`).
    Read { slot: u16 },
    /// The store to local `slot` by the function-name, dead-zone and constant rules, `initialize` where it
    /// declares the binding (`StoreLocal`).
    Assign { slot: u16, initialize: bool },
    /// The dead zone of local `slot` opened, wherever the activation keeps it (`InitializeTdz`), which
    /// defines no register.
    Open { slot: u16 },
}

impl LocalStep {
    /// Whether the step reads or writes the running activation's locals or `arguments`: its owner is the
    /// activation's (`Vm::running_owner`), not the innermost frame's, which beside the lane's frameless
    /// activations is their caller's. A clone names its frame's environment.
    pub const fn names_activation(self) -> bool {
        !matches!(self, Self::Clone { .. })
    }
}

/// The host's step `step` over its operand register, where it has one, defining `destination` where it
/// has one.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn by_host<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    step: LocalStep,
    (operand, destination): (Option<Register>, Option<Register>),
) -> Step<S::Word, F::Control> {
    stage.heap_read();
    stage.heap_write();
    let answer = frame.local_step(stage, step, operand);
    defining(stage, frame, answer, destination)
}

/// `ArgumentsLength`: the frame's own length, else the VM's.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn arguments_length<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    slot: u16,
) -> Step<S::Word, F::Control> {
    stage.heap_read();
    match frame.arguments_length(stage, slot) {
        Some(length) => defined(stage, frame, destination, Some(length)),
        None => by_host(
            stage,
            frame,
            LocalStep::ArgumentsLength { slot },
            (None, Some(destination)),
        ),
    }
}

/// `ArgumentGet`: the frame's own kept element at `index`, else the VM's read of the binding.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn argument_get<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    index: Register,
    slot: u16,
) -> Step<S::Word, F::Control> {
    let word = frame.tagged(stage, index);
    stage.heap_read();
    match frame.argument(stage, slot, word) {
        Some(read) => defined(stage, frame, destination, Some(read)),
        None => by_host(
            stage,
            frame,
            LocalStep::Argument { slot },
            (Some(index), Some(destination)),
        ),
    }
}

/// `IteratorCleanupPush`: the frame's own cleanup entry, which defines no register; a frame with no
/// cleanup stack leaves it to the general step.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn iterator_cleanup_push<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    iterator: Register,
    done: Register,
) -> Step<S::Word, F::Control> {
    stage.call(CallKind::Helper);
    match frame.iterator_push(stage, iterator, done) {
        Some(()) => Step::Value(stage.constant(0)),
        None => Step::Unresolved,
    }
}

/// `IteratorCleanupPop`: the frame's own top cleanup entry, which defines no register; an empty
/// stack leaves it to the general step, which raises.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn iterator_cleanup_pop<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
) -> Step<S::Word, F::Control> {
    stage.call(CallKind::Helper);
    match frame.iterator_pop(stage) {
        Some(()) => Step::Value(stage.constant(0)),
        None => Step::Unresolved,
    }
}

/// `LoadEnvLocal`: the slot of the frame's dense environment storage, read once through the
/// shared row (`environment::environment_slot`); the VM's binding rules where the frame holds none.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn load_environment<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    slot: u16,
) -> Step<S::Word, F::Control> {
    let Some((storage, fact)) = frame.environment(stage, slot) else {
        return by_host(
            stage,
            frame,
            LocalStep::Load { slot },
            (None, Some(destination)),
        );
    };
    let miss = frame.miss();
    let read = environment_slot(stage, storage, slot, miss).map(|value| (value, fact));
    defined(stage, frame, destination, read)
}

/// Defines `result`, where the store has one, with the stored `value` and the fact `source` holds.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn define_store_result<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    result: Option<Register>,
    source: Register,
    value: S::Word,
) {
    if let Some(result) = result {
        let fact = frame.fact(source);
        frame.write(stage, result, value, fact);
    }
}

/// The store of an environment copy: `source` moved to `result`, or the constant the store yields
/// where the instruction has none.
#[cfg(not(stencil_build))]
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn copied_environment_store<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: Register,
    result: Option<Register>,
) -> S::Word {
    match result {
        Some(result) => frame.move_register(stage, result, source),
        None => stage.constant(0),
    }
}

/// `StoreEnvLocal`: `source` to the environment slot, and to `result` where the instruction has
/// one; the VM's binding rules where the frame cannot store.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn store_environment<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (source, slot, initialize): (Register, u16, bool),
    result: Option<Register>,
) -> Step<S::Word, F::Control> {
    stage.allocate(AllocKind::Storage);
    #[cfg(not(stencil_build))]
    stage.heap_read();
    #[cfg(not(stencil_build))]
    if frame.environment_copy(stage, slot, source).is_some() {
        return Step::Value(copied_environment_store(stage, frame, source, result));
    }
    let value = frame.tagged(stage, source);
    // A window whose names resolve through its scope stores to the `with` object that has the local's name first.
    stage.heap_write();
    if frame.scoped_local_store(stage, slot, value).is_some() {
        define_store_result(stage, frame, result, source, value);
        return Step::Value(value);
    }
    if frame
        .environment_write(stage, slot, value, initialize)
        .is_none()
    {
        return by_host(
            stage,
            frame,
            LocalStep::Store { slot, initialize },
            (Some(source), result),
        );
    }
    define_store_result(stage, frame, result, source, value);
    Step::Value(value)
}

/// `ForInNext`: the VM's next key, or `Value::DELETED` where none is left, which takes the jump. An
/// exhausted step writes nothing: the destination keeps the word it held, as the general step leaves it.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn for_in_next<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    state: Register,
) -> Step<S::Word, F::Control> {
    stage.heap_read();
    stage.allocate(AllocKind::Storage);
    match frame.for_in_next(stage, state) {
        Some((key, fact)) => {
            let exhausted = stage.eq_imm(key, Value::DELETED.to_bits());
            let kept = frame.tagged(stage, destination);
            let word = stage.select(exhausted, kept, key);
            frame.write(stage, destination, word, fact);
            Step::Control(frame.branch(stage, exhausted))
        }
        None => Step::Unresolved,
    }
}

/// `EnumeratedGet`: where the frame reads live records (`Frame::for_in_valid_flags`), the key's listed
/// slot under the state's memo (`iteration::for_in_keyed_get`); any other read, and a frame that
/// reads none, take the element read the VM makes.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn enumerated_get<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    [state, base, key]: [Register; 3],
) -> Step<S::Word, F::Control> {
    stage.heap_read();
    if let Some(flags) = frame.for_in_valid_flags(stage) {
        let (state_word, base_word, key_word) = (
            frame.tagged(stage, state),
            frame.tagged(stage, base),
            frame.tagged(stage, key),
        );
        let miss = frame.miss();
        if let Some(value) = for_in_keyed_get(
            stage,
            state_word,
            base_word,
            key_word,
            flags,
            miss,
        ) {
            return Step::Value(value);
        }
    }
    stage.heap_read();
    let answer = frame.enumerated_get(stage, base, key);
    defining(stage, frame, answer, Some(destination))
}
