//! The call-family forms: the general form each call-family record runs where its staged row declines.

#[cfg(not(stencil_build))]
use crate::bytecode::Op;

/// The general forms of the call-family records a frame may run where its staged row declines
/// (`CallFrame::call_general`): the call's operands are the record's own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum CallForm {
    /// A call through a callee register and a receiver register, over a window (`Call`, direct eval included).
    Plain,
    /// A call that passes the activation's `arguments` as its last argument (`CallForwardingArguments`).
    Forwarding,
    /// A call whose one argument register holds the array to apply (`CallArray`).
    Array,
    /// A call whose one argument register holds the iterable to spread (`CallSpread`).
    Spread,
    /// A call of a function the record names (`CallKnown`).
    Known,
    /// A method call through its receiver register (`CallMethod`).
    Method,
    /// A method call on the activation's `this` (`CallThisMethod`).
    ThisMethod,
    /// A construction, plain, applied or `super(...)` (`Construct`).
    Construct,
    /// A first-call stub's call of its chunk (`CallFirstChunk`).
    FirstChunk,
}

#[cfg(not(stencil_build))]
/// The general form of the call-family opcode `op`, else `None`: the records the call runner answers
/// (`vm::dispatch`'s `Runner::Call`).
#[cfg(not(stencil_build))]
pub(crate) const fn general_call_form(op: Op) -> Option<CallForm> {
    Some(match op {
        Op::Call => CallForm::Plain,
        Op::CallForwardingArguments => CallForm::Forwarding,
        Op::CallArray => CallForm::Array,
        Op::CallSpread => CallForm::Spread,
        Op::CallKnown => CallForm::Known,
        Op::CallMethod => CallForm::Method,
        Op::CallThisMethod => CallForm::ThisMethod,
        Op::Construct => CallForm::Construct,
        Op::CallFirstChunk => CallForm::FirstChunk,
        _ => return None,
    })
}
