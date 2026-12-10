//! The local-slot operations of `step`: plain and checked slot reads and writes, initialization, and
//! the `++` and `--` of a local.
use super::*;
use crate::staged::LocalStep;

/// The kinds of the local-slot operations (`local_step_of`).
pub(super) const LOCAL_KINDS: &[u16] = &[
    super::op_kind::LOAD_LOCAL_PLAIN,
    super::op_kind::STORE_LOCAL_PLAIN,
    super::op_kind::LOAD_LOCAL_CHECKED,
    super::op_kind::STORE_LOCAL_CHECKED,
    super::op_kind::INITIALIZE_LOCAL,
];

/// The operations that read or write a local through the frame.
#[inline(always)]
pub(super) fn local_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::LoadLocalPlain { destination, slot } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::LOAD_LOCAL_PLAIN]) } {
                load_plain_local(stage, frame, destination, slot)
            } else {
                unreachable!()
            }
        }
        Operation::StoreLocalPlain {
            source,
            slot,
            result,
        } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::STORE_LOCAL_PLAIN]) } {
                store_plain_local(stage, frame, source, slot, result)
            } else {
                unreachable!()
            }
        }
        rest => local_checked_step_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The checked slot reads and writes and the initialization of `local_step_of`, and its catch-all.
#[inline(always)]
fn local_checked_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::LoadLocalChecked {
            destination,
            slot,
            numeric,
        } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::LOAD_LOCAL_CHECKED]) } {
                load_checked_local(stage, frame, destination, slot, numeric)
            } else {
                unreachable!()
            }
        }
        Operation::StoreLocalChecked {
            source,
            slot,
            result,
            initializing,
        } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::STORE_LOCAL_CHECKED]) } {
                store_checked_local(stage, frame, source, slot, result, initializing)
            } else {
                unreachable!()
            }
        }
        rest => local_initialize_step_of::<KIND, _, _>(stage, frame, rest),
    }
}

/// The initialization arm of `local_step_of`, and its catch-all.
#[inline(always)]
fn local_initialize_step_of<const KIND: u16, S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation {
        Operation::InitializeLocal { slot } => {
            if const { super::op_kind::admits(KIND, &[super::op_kind::INITIALIZE_LOCAL]) } {
                initialize_local(stage, frame, slot)
            } else {
                unreachable!()
            }
        }
        _ => {
            if const { super::op_kind::outside(KIND, LOCAL_KINDS) } {
                Step::Unresolved
            } else {
                unreachable!()
            }
        }
    }
}

/// A plain local read: an `arguments` binding is the frame's to answer (`EnvironmentFrame::arguments_binding`); any
/// other slot, or a frame that declines, is the slot's own read.
#[inline(always)]
fn load_plain_local<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    slot: u16,
) -> Step<S::Word, F::Control> {
    let value = match read_arguments_binding(stage, frame, destination, slot) {
        Some(value) => Some(value),
        None => read_local(stage, frame, destination, slot, frame.local_miss()),
    };
    match value {
        Some(value) => Step::Value(value),
        None => Step::Unresolved,
    }
}

/// A plain local write, and the result register's copy of the stored value where it names one.
#[inline(always)]
fn store_plain_local<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: Register,
    slot: u16,
    result: Option<Register>,
) -> Step<S::Word, F::Control> {
    let Some(value) = write_local(stage, frame, source, slot, frame.local_miss()) else {
        return Step::Unresolved;
    };
    if let Some(result) = result {
        let fact = frame.tagged_fact(source);
        frame.write(stage, result, value, fact);
    }
    Step::Value(value)
}

/// A checked local read: a numeric read leaves the row, and an `arguments` binding is initialized from
/// entry, so the frame's answer skips the check.
#[inline(always)]
fn load_checked_local<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    destination: Register,
    slot: u16,
    numeric: bool,
) -> Step<S::Word, F::Control> {
    if numeric {
        return Step::Unresolved;
    }
    if let Some(value) = read_arguments_binding(stage, frame, destination, slot) {
        return Step::Value(value);
    }
    match read_initialized_local(stage, frame, destination, slot, frame.miss()) {
        Some(value) => Step::Value(value),
        None => by_binding_rules(stage, frame, LocalStep::Read { slot }, (None, Some(destination))),
    }
}

/// The host's step `step` over a local by the binding rules, where the frame's own slot access left it.
fn by_binding_rules<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    step: LocalStep,
    (operand, destination): (Option<Register>, Option<Register>),
) -> Step<S::Word, F::Control> {
    let answer = frame.local_step(stage, step, operand);
    crate::staged::callout::defining(stage, frame, answer, destination)
}

/// A checked local write: an initializing store writes the slot, any other store writes an initialized
/// one.
#[inline(always)]
fn store_checked_local<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    source: Register,
    slot: u16,
    result: Option<Register>,
    initializing: bool,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    let stored = if initializing {
        write_local(stage, frame, source, slot, Some(miss))
    } else {
        write_initialized_local(stage, frame, source, slot, miss)
    };
    let Some(value) = stored else {
        let step = LocalStep::Assign { slot, initialize: initializing };
        return by_binding_rules(stage, frame, step, (Some(source), result));
    };
    if let Some(result) = result {
        let fact = frame.tagged_fact(source);
        frame.write(stage, result, value, fact);
    }
    Step::Value(value)
}

/// `InitializeLocal`: the slot takes the hole, the marker of a binding not yet initialized.
#[inline(always)]
fn initialize_local<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    slot: u16,
) -> Step<S::Word, F::Control> {
    let hole = stage.constant(crate::Value::DELETED.to_bits());
    let miss = frame.local_miss();
    if frame.store_local(stage, slot, hole, miss) {
        Step::Value(hole)
    } else {
        by_binding_rules(stage, frame, LocalStep::Open { slot }, (None, None))
    }
}

/// `local_step_of` for any operation.
#[inline(always)]
fn local_step<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    local_step_of::<{ super::op_kind::ANY }, S, F>(stage, frame, operation)
}

/// `IncDecLocal`: the `++` (or `--`) of `source` written to frame local `local`, by the Number step of an
/// int32 or binary64 operand, else the VM's update (`Frame::general_update`). Defines the updated value.
#[inline(always)]
pub(super) fn inc_dec_local<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    local: Register,
    source: Register,
    decrement: bool,
) -> Step<S::Word, F::Control> {
    let miss = frame.miss();
    let operation = if decrement {
        crate::vm::operations::NumberArithmetic::Subtract
    } else {
        crate::vm::operations::NumberArithmetic::Add
    };
    let operand = crate::bytecode::Operand::register(source);
    let Some((word, fact)) = inc_dec_word(stage, frame, operation, operand, miss) else {
        return inc_dec_local_by_vm(stage, frame, local, source, decrement);
    };
    if frame.store_numeric_local(stage, local, word, fact) {
        Step::Value(word)
    } else {
        Step::Unresolved
    }
}

/// The updated word and its fact for `operand` plus or minus one, by the int32 step where the operand is an
/// int32 that does not overflow, else by the binary64 step; `None` where neither holds.
#[inline(always)]
fn inc_dec_word<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: crate::vm::operations::NumberArithmetic,
    operand: crate::bytecode::Operand,
    miss: S::Miss,
) -> Option<(S::Word, F::Fact)> {
    match frame
        .int_operand(stage, operand, miss)
        .map(super::Int32::word)
    {
        Some(value) => {
            let one = stage.i32_constant(1);
            let (sum, overflowed) = stage.int_arithmetic(operation, value, one);
            match stage.guard_false(overflowed, miss) {
                Some(()) => Some((frame.int_result(stage, sum), frame.int_fact())),
                None => None,
            }
        }
        None => match frame
            .number_operand(stage, operand, miss)
            .map(super::Float64::word)
        {
            Some(number) => {
                let one = stage.f64_constant(1.0);
                Some((
                    stage.float_arithmetic(operation, number, one),
                    frame.number_fact(),
                ))
            }
            None => None,
        },
    }
}

/// The VM's update of `source` written to local `local` (`inc_dec_local`'s other operands).
#[inline(always)]
fn inc_dec_local_by_vm<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    local: Register,
    source: Register,
    decrement: bool,
) -> Step<S::Word, F::Control> {
    if !frame.general_operators() {
        return Step::Unresolved;
    }
    match frame.general_update(stage, super::NumericUpdate::Step { decrement }, source) {
        // The update has run, so the local must take it: a frame that answers an update keeps its locals.
        Some((word, fact)) => {
            assert!(
                frame.store_numeric_local(stage, local, word, fact),
                "a frame that answers an update keeps its numeric local"
            );
            Step::Value(word)
        }
        None => Step::Unresolved,
    }
}
