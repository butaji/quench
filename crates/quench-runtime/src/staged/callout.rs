//! The VM operations a staged row calls out for when its own words do not decide it, named as
//! data. A frame answers one in place (`Frame::vm_step`): the interpreter's frame calls the VM
//! method, the lane specializer's frame calls the lane helper that decodes the record and makes
//! the same step (`dispatch_fast::vm_operation_step`), and a frame with no host declines.

use super::{Arguments, NumericFrame, NumericStage, Operation, Protocol, Register, Step};
use crate::bytecode::Operand;
#[cfg(not(stencil_build))]
use smallvec::SmallVec;

/// Argument values a call-out's list holds inline on the stack before it spills to the heap.
#[cfg(not(stencil_build))]
const CALL_OUT_INLINE_ARGUMENTS: usize = 8;

#[path = "callout/lowering.rs"]
mod lowering;
#[path = "callout/vocabulary.rs"]
mod vocabulary;
pub use vocabulary::{CallOut, NumericUpdate};

/// The registers the VM reads for a `CallOut`: up to two of fixed place, and a list a call
/// passes (`Arguments`), which a handle names without copying it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Operands {
    /// The fixed operands: a register or a program constant (`Operand`).
    pub fixed: [Option<Operand>; 2],
    pub(crate) list: Option<Arguments>,
}

/// The values of a `CallOut`'s operands, read by the tier from its own registers or constants.
pub struct OperandValues<V> {
    pub(crate) fixed: [Option<V>; 2],
    #[cfg(not(stencil_build))]
    pub(crate) list: SmallVec<[V; CALL_OUT_INLINE_ARGUMENTS]>,
}

impl Operands {
    /// Operands of register place alone.
    fn of_fixed(fixed: [Option<Register>; 2]) -> Self {
        Self::of_operands(fixed.map(|register| register.map(Operand::register)))
    }

    /// Operands of fixed place alone, each a register or a constant.
    const fn of_operands(fixed: [Option<Operand>; 2]) -> Self {
        Self { fixed, list: None }
    }

    /// Every register the operands name, with the list's resolved by `records` (the call records
    /// of a method site; a window needs none). A constant operand names no register.
    pub fn registers<'a>(self, records: &'a [Register]) -> impl Iterator<Item = Register> + 'a {
        self.fixed
            .into_iter()
            .flatten()
            .filter_map(Operand::register_index)
            .chain(
                self.list
                    .into_iter()
                    .flat_map(move |list| list.registers(records)),
            )
    }

    /// The operands' values, each operand read by `read` in the order `registers` names them, the
    /// list's as registers.
    #[cfg(not(stencil_build))]
    pub fn read<V>(
        self,
        records: &[Register],
        mut read: impl FnMut(Operand) -> V,
    ) -> OperandValues<V> {
        let fixed = self.fixed.map(|operand| operand.map(&mut read));
        let mut list = SmallVec::new();
        if let Some(arguments) = self.list {
            list.extend(
                arguments
                    .registers(records)
                    .map(Operand::register)
                    .map(&mut read),
            );
        }
        OperandValues { fixed, list }
    }
}

impl CallOut {
    /// The operands and operator of a step the VM decides from the two words alone, with no
    /// effect: `===` and `!==` (`Vm::strict_equal`), as a decision or a value. It runs no guest
    /// code, allocates nothing and never raises, so a tier may ask a pure helper of the words
    /// (`dispatch_fast::lane_decide`) instead of making the step in place.
    pub fn word_decision(self) -> Option<([Register; 2], u32)> {
        use crate::vm::operations::{equality_binary_operator, equality_operator};
        match self {
            Self::Decide {
                left,
                right,
                operator,
            } if equality_operator(operator).is_some_and(|(strict, _)| strict) => {
                Some(([left, right], operator))
            }
            Self::Equality {
                left,
                right,
                strict: true,
                negated,
            } => Some((
                [left.register_index()?, right.register_index()?],
                equality_binary_operator(true, negated),
            )),
            _ => None,
        }
    }

    /// Whether the step reads or writes the locals of the running activation, or resolves a name
    /// through its bindings (`Vm::load_name` searches its scope): its owner is the activation's
    /// (`Vm::running_owner`), not the innermost frame's, which beside the lane's frameless
    /// activations is their caller's.
    pub fn names_activation(self) -> bool {
        matches!(
            self,
            Self::LoadEnvLocal { .. }
                | Self::StoreEnvLocal { .. }
                | Self::LoadName { .. }
                | Self::GlobalTypeof { .. }
                | Self::GlobalWrite { .. }
                | Self::GlobalLexicalLoad { .. }
                | Self::GlobalLexicalStore { .. }
                | Self::ArgumentsLength { .. }
                | Self::ArgumentGet { .. }
        ) || self.owns_activation_variable()
    }

    /// Whether the step is an activation variable's (`Protocol::Owned`: a local, a `var` binding or a TDZ of the
    /// running activation), resolves or deletes a name through its scope (`ResolveName`, `DeleteName`: a `with`
    /// object or a direct eval's binding of a resumed generator's window), or makes a closure over its environment
    /// at its binding site: the owner of the running activation makes it, as `names_activation` steps are.
    #[cfg(not(stencil_build))]
    fn owns_activation_variable(self) -> bool {
        use super::protocol_literals::LiteralStep;
        use super::protocol_values::ValueStep;
        matches!(
            self,
            Self::Protocol {
                step: Protocol::Owned(_)
                    | Protocol::Value(ValueStep::ResolveName { .. } | ValueStep::DeleteName { .. })
                    | Protocol::Literal(LiteralStep::Closure { .. }),
                ..
            }
        )
    }

    #[cfg(stencil_build)]
    fn owns_activation_variable(self) -> bool {
        false
    }

    /// The registers the VM reads, in the order its operation takes them: the first operand
    /// then the second, which is the only one an operation of a single operand has, then the
    /// list of arguments a call passes.
    pub fn operands(self) -> Operands {
        let fixed = match self {
            Self::Equality { left, right, .. }
            | Self::Binary { left, right, .. }
            | Self::DecideOperand { left, right, .. }
            | Self::LoadElement {
                base: left,
                key: right,
            } => return Operands::of_operands([Some(left), Some(right)]),
            Self::Delete {
                base: left,
                key: right,
                ..
            }
            | Self::Decide { left, right, .. }
            | Self::EnumeratedGet {
                base: left,
                key: right,
            } => [Some(left), Some(right)],
            Self::PropertyKey { source: operand }
            | Self::ForInNext { state: operand } => [None, Some(operand)],
            Self::ArgumentGet { index, .. } => [Some(index), None],
            _ => return self.store_operands(),
        };
        Operands::of_fixed(fixed)
    }

    /// `operands` of the store rows, which name a register or the frame's `this`, and a window.
    fn store_operands(self) -> Operands {
        match self {
            Self::StoreField { object, value, .. } => Operands::of_fixed([object, Some(value)]),
            Self::StoreElement {
                object,
                index,
                value,
                ..
            } => Operands {
                fixed: [
                    Some(Operand::register(object)),
                    Some(Operand::register(index)),
                ],
                list: Some(Arguments::Window {
                    first: value,
                    count: 1,
                }),
            },
            _ => self.operands_rest(),
        }
    }

    /// `operands` of the rows past its first group: the environment, accessor, protocol and call rows.
    fn operands_rest(self) -> Operands {
        let fixed = match self {
            Self::StoreEnvLocal {
                source: operand, ..
            }
            | Self::GlobalWrite {
                source: operand, ..
            }
            | Self::GlobalLexicalStore {
                source: operand, ..
            } => [Some(operand), None],
            Self::LoadEnvLocal { .. }
            | Self::ArgumentsLength { .. }
            | Self::GlobalTypeof { .. }
            | Self::LoadName { .. }
            | Self::CloneEnv { .. }
            | Self::LoadField { .. }
            | Self::GlobalLexicalLoad { .. } => [None, None],
            Self::Accessor { receiver, .. } => [Some(receiver), None],
            Self::Protocol { operands, .. } => operands,
            _ => return self.call_operands(),
        };
        Operands::of_fixed(fixed)
    }

    /// `operands` of the call rows: a spread call's callee and receiver with its argument list, and
    /// a `super` call's callee with its argument list.
    fn call_operands(self) -> Operands {
        match self {
            Self::Spread {
                callee,
                receiver,
                arguments,
                ..
            } => Operands {
                fixed: [
                    Some(Operand::register(callee)),
                    Some(Operand::register(receiver)),
                ],
                list: Some(arguments),
            },
            Self::SuperCall {
                callee, arguments, ..
            } => Operands {
                fixed: [Some(Operand::register(callee)), None],
                list: Some(arguments),
            },
            _ => unreachable!("`operands` takes the first group"),
        }
    }
}

/// A store row's VM call-out where the frame takes the general operations in place
/// (`NumericFrame::general_stores`): the word the store answers, else `None`, where the row leaves.
#[inline(always)]
pub(super) fn storing<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    call: CallOut,
) -> Option<S::Word> {
    if !frame.general_stores() {
        return None;
    }
    frame.vm_step(stage, call, None).map(|(word, _)| word)
}

/// A load row's VM call-out, defining `destination`, where the frame takes the general reads in place
/// (`NumericFrame::general_loads`); otherwise the row leaves.
#[inline(always)]
pub(super) fn loading<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    call: CallOut,
    destination: Register,
) -> Step<S::Word, F::Control> {
    if !frame.general_loads() {
        return Step::Unresolved;
    }
    calling(stage, frame, call, Some(destination))
}

/// A row whose operation is the VM's: the frame makes it, and the word it defines, if any, is
/// `destination`'s; a frame with no host leaves it to the interpreter.
#[inline(always)]
pub(super) fn calling<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    call: CallOut,
    destination: Option<Register>,
) -> Step<S::Word, F::Control> {
    let answer = frame.vm_step(stage, call, destination);
    defining(stage, frame, answer, destination)
}

/// The step of a frame's answer to an operation a row's words leave to it (`Frame::vm_step`,
/// `Frame::general_unary`, `Frame::general_update`): its word, written to `destination` with its fact; unresolved without one.
#[inline(always)]
pub(super) fn defining<S: NumericStage, F: NumericFrame<S>>(
    stage: &mut S,
    frame: &mut F,
    answer: Option<(S::Word, F::Fact)>,
    destination: Option<Register>,
) -> Step<S::Word, F::Control> {
    match answer {
        Some((value, fact)) => {
            if let Some(destination) = destination {
                frame.write(stage, destination, value, fact);
            }
            Step::Value(value)
        }
        None => Step::Unresolved,
    }
}
