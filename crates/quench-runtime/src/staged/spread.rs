//! The calls whose arguments the VM gathers, as call-out rows: a call with a spread argument
//! (`CallSpread`, `CallArray`) and `super(...)`. Their arguments are an iterable to spread (guest
//! code), an array to apply, or registers a construction passes; callee, receiver and argument
//! registers are operands (`GatheredCall::operands`), and the VM's call or construction is the one
//! definition every tier runs (`HostStepFrame::gathered_call`).

use crate::staged::CallKind;
use super::callout::defining;
use super::{ArenaStage, Arguments, NumericFrame, NumericStage, Operation, Step};
use crate::bytecode::{Operand, Register};
#[cfg(not(stencil_build))]
use crate::bytecode::{ConstructArguments, SpreadRoute, WideInstruction};
#[cfg(not(stencil_build))]
use smallvec::SmallVec;

#[cfg(not(stencil_build))]
use crate::vm::call_arguments::INLINE_ARGUMENTS;

/// What the argument registers of a call-out call hold.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Passing {
    /// The values to pass, in the registers of the window.
    Values,
    /// One register holding an array whose elements are the arguments.
    Array,
    /// One register holding an iterable, whose values are spread into the arguments.
    Iterable,
    /// One register holding a rest parameter kept as a view (`CallRest`): its array, spread as
    /// `Iterable` spreads one, or `undefined`, for the values the activation kept past its fixed
    /// parameters.
    Rest,
}

/// A call whose arguments the VM gathers (`HostStepFrame::gathered_call`): a spread call of `callee` with
/// `receiver`, or, with no receiver, a `super(...)` construction of `callee` with the running activation's
/// `new.target`. The arguments are the registers `arguments` names, passed as `passing` says.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GatheredCall {
    pub callee: Register,
    pub receiver: Option<Register>,
    pub arguments: Arguments,
    pub passing: Passing,
}

impl<W, P> Operation<W, P> {
    /// The call whose arguments the VM gathers: a spread call or a `super(...)` construction.
    pub fn gathered_call(&self) -> Option<(GatheredCall, Option<Register>)> {
        match *self {
            Self::SpreadCall { destination, callee, receiver, arguments, passing } => Some((
                GatheredCall { callee, receiver: Some(receiver), arguments, passing },
                Some(destination),
            )),
            Self::SuperCall { destination, callee, arguments, passing } => Some((
                GatheredCall { callee, receiver: None, arguments, passing },
                Some(destination),
            )),
            _ => None,
        }
    }
}

impl GatheredCall {
    /// An array call passes the array's elements. An iterable can run
    /// guest code while gathering, and a super construction needs new.target.
    pub(super) fn applied(self, destination: Option<Register>) -> Option<(super::Invocation, Register)> {
        let (Passing::Array, Arguments::Window { first, count: 1 }) =
            (self.passing, self.arguments)
        else {
            return None;
        };
        let site = super::Invocation {
            callee: super::Callee::Register(self.callee),
            receiver: super::Receiver::Register(self.receiver?),
            arguments: self.arguments,
            result: destination?,
            returns: false,
            forwards: false,
        };
        Some((site, first))
    }

    /// The supplied temporary is used only as this call's argument array.
    /// Its elements may be forwarded if the array itself is dead after the call.
    #[cfg(not(stencil_build))]
    #[inline]
    pub fn applied_from(instruction: WideInstruction, temp: Register) -> Option<super::Invocation> {
        let (plain, returning) = instruction.split_return();
        let (call, result) = decode::<(), ()>(plain)?.gathered_call()?;
        let (mut site, array) = call.applied(result)?;
        if array != temp || call.callee == temp || call.receiver == Some(temp) {
            return None;
        }
        site.returns = returning;
        Some(site)
    }

    /// The registers the VM reads, in the order its call takes them: the callee, the receiver, then the
    /// argument registers.
    pub fn operands(self) -> Operands {
        Operands {
            fixed: [
                Some(Operand::register(self.callee)),
                self.receiver.map(Operand::register),
            ],
            list: self.arguments,
        }
    }
}

/// The registers the VM reads for a `GatheredCall`: up to two of fixed place, and the list the call passes
/// (`Arguments`), which a handle names without copying it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Operands {
    pub fixed: [Option<Operand>; 2],
    pub(crate) list: Arguments,
}

/// The values of a `GatheredCall`'s operands, read by the tier from its own registers.
pub struct OperandValues<V> {
    pub(crate) fixed: [Option<V>; 2],
    #[cfg(not(stencil_build))]
    pub(crate) list: SmallVec<[V; INLINE_ARGUMENTS]>,
}

impl Operands {
    /// Every register the operands name, with the list's resolved by `records` (the call records
    /// of a method site; a window needs none).
    pub fn registers<'a>(self, records: &'a [Register]) -> impl Iterator<Item = Register> + 'a {
        self.fixed
            .into_iter()
            .flatten()
            .filter_map(Operand::register_index)
            .chain(self.list.registers(records))
    }

    /// The operands' values, each operand read by `read` in the order `registers` names them, the
    /// list's as registers.
    #[cfg(not(stencil_build))]
    pub fn read<V>(self, records: &[Register], mut read: impl FnMut(Operand) -> V) -> OperandValues<V> {
        let fixed = self.fixed.map(|operand| operand.map(&mut read));
        let mut list = SmallVec::new();
        list.extend(self.list.registers(records).map(Operand::register).map(&mut read));
        OperandValues { fixed, list }
    }
}

/// Project just the argument source. Handler selection can ask this question
/// without decoding the other name operations or building a register window.
#[cfg(not(stencil_build))]
#[inline]
pub(super) fn passing(instruction: WideInstruction) -> Option<Passing> {
    let mode = match instruction.op().spread_route() {
        SpreadRoute::Iterable => Passing::Iterable,
        SpreadRoute::Rest => Passing::Rest,
        SpreadRoute::Array => Passing::Array,
        SpreadRoute::SuperConstruct | SpreadRoute::Other => return None,
    };
    (!instruction.direct_eval() && !instruction.parameter_eval()).then_some(mode)
}

/// The call-out row of a spread call or super construction. The host decides direct eval.
#[cfg(not(stencil_build))]
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn decode<W, P>(instruction: WideInstruction) -> Option<Operation<W, P>> {
    if matches!(instruction.op().spread_route(), SpreadRoute::SuperConstruct) {
        return instruction.is_super_construct().then(|| super_call(instruction));
    }
    let passing = passing(instruction)?;
    let window = instruction.call_window();
    Some(Operation::SpreadCall {
        destination: instruction.result_register(),
        callee: instruction.register_b(),
        receiver: instruction.register_c(),
        arguments: Arguments::Window {
            first: window.base,
            count: window.count,
        },
        passing,
    })
}

/// A super construction row: the arguments are the window of values the construction holds, or
/// the one register of an applied array.
#[cfg(not(stencil_build))]
fn super_call<W, P>(instruction: WideInstruction) -> Operation<W, P> {
    let (arguments, passing) = match instruction.construct_arguments() {
        ConstructArguments::Registers(window) => (
            Arguments::Window {
                first: window.base,
                count: window.count,
            },
            Passing::Values,
        ),
        ConstructArguments::Array(register) => (
            Arguments::Window {
                first: register,
                count: 1,
            },
            Passing::Array,
        ),
    };
    Operation::SuperCall {
        destination: instruction.result_register(),
        callee: instruction.register_b(),
        arguments,
        passing,
    }
}

/// Run a spread call or a super construction: the VM's own, defining `destination`.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn step_of<S: NumericStage + ArenaStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    operation: Operation<S::Word, S::Proof>,
) -> Step<S::Word, F::Control> {
    match operation.gathered_call() {
        Some((call, destination)) => {
            stage.call(CallKind::Guest);
            if let Some((site, array)) = call.applied(destination)
                && let Some(value) = frame.call_array(stage, &site, array)
            {
                return Step::Value(value);
            }
            stage.call(CallKind::Guest);
            let answer = frame.gathered_call(stage, call);
            defining(stage, frame, answer, destination)
        }
        None => Step::Unresolved,
    }
}

#[cfg(test)]
#[path = "spread/tests.rs"]
mod tests;
