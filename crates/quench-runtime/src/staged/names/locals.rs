//! The frame-local rows: the arguments, the environment slots, the for-in and enumeration state, and
//! the iterator cleanup stack. Each is one definition every tier runs, answered by the frame or
//! left to the VM's callout.
use super::super::environment::environment_slot;
use super::super::iteration::for_in_keyed_get;
use super::*;
use crate::Value;

/// `ArgumentsLength`: the frame's own length, else the VM's.
#[inline(always)]
pub(super) fn arguments_length<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    slot: u16,
) -> Step<S::Word, F::Control> {
    match frame.arguments_length(stage, slot) {
        Some(length) => defined(stage, frame, destination, Some(length)),
        None => calling(
            stage,
            frame,
            CallOut::ArgumentsLength { slot },
            Some(destination),
        ),
    }
}

/// `ArgumentGet`: the frame's own kept element at `index`, else the VM's read of the binding.
#[inline(always)]
pub(super) fn argument_get<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    index: Register,
    slot: u16,
) -> Step<S::Word, F::Control> {
    let word = frame.tagged(stage, index);
    match frame.argument(stage, slot, word) {
        Some(read) => defined(stage, frame, destination, Some(read)),
        None => calling(
            stage,
            frame,
            CallOut::ArgumentGet { index, slot },
            Some(destination),
        ),
    }
}

/// `IteratorCleanupPush`: the frame's own cleanup entry, which defines no register; a frame with no
/// cleanup stack leaves it to the general step.
#[inline(always)]
pub(super) fn iterator_cleanup_push<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    iterator: Register,
    done: Register,
) -> Step<S::Word, F::Control> {
    match frame.iterator_push(stage, iterator, done) {
        Some(()) => Step::Value(stage.constant(0)),
        None => Step::Unresolved,
    }
}

/// `IteratorCleanupPop`: the frame's own top cleanup entry, which defines no register; an empty
/// stack leaves it to the general step, which raises.
#[inline(always)]
pub(super) fn iterator_cleanup_pop<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
) -> Step<S::Word, F::Control> {
    match frame.iterator_pop(stage) {
        Some(()) => Step::Value(stage.constant(0)),
        None => Step::Unresolved,
    }
}

/// `LoadEnvLocal`: the slot of the frame's dense environment storage, read once through the
/// shared row (`environment::environment_slot`); the VM's binding rules where the frame holds none.
#[inline(always)]
pub(super) fn load_environment<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    slot: u16,
) -> Step<S::Word, F::Control> {
    let Some((storage, fact)) = frame.environment(stage) else {
        return calling(
            stage,
            frame,
            CallOut::LoadEnvLocal { slot },
            Some(destination),
        );
    };
    let miss = frame.miss();
    let read = environment_slot(stage, storage, slot, miss).map(|value| (value, fact));
    defined(stage, frame, destination, read)
}

/// Defines `result`, where the store has one, with the stored `value` and the fact `source` holds.
#[inline(always)]
fn define_store_result<S: NumericStage, F: NumericFrame<S>>(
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
#[inline(always)]
fn copied_environment_store<S: NumericStage, F: NumericFrame<S>>(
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
#[inline(always)]
pub(super) fn store_environment<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    (source, slot, initialize): (Register, u16, bool),
    result: Option<Register>,
) -> Step<S::Word, F::Control> {
    #[cfg(not(stencil_build))]
    if frame.environment_copy(stage, slot, source).is_some() {
        return Step::Value(copied_environment_store(stage, frame, source, result));
    }
    let value = frame.tagged(stage, source);
    // A window whose names resolve through its scope stores to the `with` object that has the local's name first.
    if frame.scoped_local_store(stage, slot, value).is_some() {
        define_store_result(stage, frame, result, source, value);
        return Step::Value(value);
    }
    if frame
        .environment_write(stage, slot, value, initialize)
        .is_none()
    {
        return calling(
            stage,
            frame,
            CallOut::StoreEnvLocal {
                source,
                slot,
                initialize,
            },
            result,
        );
    }
    define_store_result(stage, frame, result, source, value);
    Step::Value(value)
}

/// `ForInNext`: the VM's next key, or `Value::DELETED` where none is left, which takes the jump. An
/// exhausted step writes nothing: the destination keeps the word it held, as the general step leaves it.
#[inline(always)]
pub(super) fn for_in_next<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    state: Register,
) -> Step<S::Word, F::Control> {
    match frame.vm_step(stage, CallOut::ForInNext { state }, Some(destination)) {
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

/// `EnumeratedGet`: where the frame reads live records (`Frame::heap_records`), the key's listed
/// slot under the state's memo (`iteration::for_in_keyed_get`); any other read, and a frame that
/// reads none, take the element read the VM makes.
#[inline(always)]
pub(super) fn enumerated_get<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    [state, base, key]: [Register; 3],
) -> Step<S::Word, F::Control> {
    if let Some((arrays, objects, epoch)) = frame.heap_records(stage) {
        let (state_word, base_word, key_word) = (
            frame.tagged(stage, state),
            frame.tagged(stage, base),
            frame.tagged(stage, key),
        );
        let miss = frame.miss();
        if let Some(value) = for_in_keyed_get(
            stage,
            (arrays, objects),
            state_word,
            base_word,
            key_word,
            epoch,
            miss,
        ) {
            return Step::Value(value);
        }
    }
    calling(
        stage,
        frame,
        CallOut::EnumeratedGet { base, key },
        Some(destination),
    )
}
