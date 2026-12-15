//! The forms of a call instruction as data: where its callee, receiver and arguments live and
//! where its result goes. A form is decoded once from the record and the function's tables
//! (`DecodeContext`); the call protocol (`protocol`, `invoke`) reads these and never the opcode:
//!
//! - a callee is a register, a function the record names (`CallKnown`), or a method the site
//!   names, which the receiver's property rows load;
//! - a receiver is a register, the activation's `this` (through an optional field path), the
//!   `undefined` of a known call, or the object a construction's plan allocates;
//! - the arguments are a window of consecutive registers, or a list of registers the call
//!   records keep.

use crate::bytecode::Atom;
#[cfg(not(stencil_build))]
use super::DecodeContext;
#[cfg(stencil_build)]
use quench_edge::FunctionId;
use crate::bytecode::Register;
#[cfg(not(stencil_build))]
use crate::bytecode::{
    ConstructArguments, ImmediateLayout, MethodReceiver, Op, RETURN_REGISTER, WideInstruction,
};

/// The row of a plain call: a call through a callee register, a receiver register and a window
/// of arguments. `CallForm::of` reads its record as `CallForm::Plain` (the call arm), and
/// `Invocation::operands` reads the same record's callee and receiver.
#[cfg(not(stencil_build))]

/// A function of the running program, by its index (`CallKnown`).
pub type FunctionId = u16;

/// The registers a method call passes: `count` entries of the program's method arguments from
/// `start`, in the order the arguments are passed, not necessarily consecutive.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RegisterList {
    pub start: u32,
    pub count: u16,
}

impl RegisterList {
    /// The registers the list names in `records`; none where the records do not hold them.
    pub fn registers(self, records: &[Register]) -> &[Register] {
        let start = self.start as usize;
        records
            .get(start..start + usize::from(self.count))
            .unwrap_or(&[])
    }
}

/// Where a call's arguments are.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Arguments {
    /// `count` consecutive registers from `first`.
    Window { first: Register, count: u16 },
    /// The registers of a call record's list.
    List(RegisterList),
}

impl Arguments {
    /// How many arguments the call passes.
    #[inline]
    pub const fn count(self) -> u16 {
        match self {
            Self::Window { count, .. } | Self::List(RegisterList { count, .. }) => count,
        }
    }

    /// The registers the arguments name: a window's consecutive ones, or the list's in `records`.
    pub fn registers(self, records: &[Register]) -> impl DoubleEndedIterator<Item = Register> + Clone + '_ {
        let (window, listed) = match self {
            Self::Window { first, count } => ((first.raw()..first.raw() + count).map(Register::from_raw), &[][..]),
            Self::List(list) => ((0..0).map(Register::from_raw), list.registers(records)),
        };
        window.chain(listed.iter().copied())
    }

    /// The first register past a window; a list's registers are the call records' to name.
    pub(crate) const fn window_end(self) -> u32 {
        match self {
            Self::Window { first, count } => first.raw() as u32 + count as u32,
            Self::List(_) => 0,
        }
    }
}

/// Where a call's callee comes from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Callee {
    /// The value of a register, whose identity the call binds to or checks.
    Register(Register),
    /// A function of the program the record names: its identity is a static operand.
    Known(FunctionId),
    /// The property `atom` of the receiver, through method site `site`.
    Method { atom: Atom, site: u32 },
}

/// Where a call's receiver comes from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Receiver {
    Register(Register),
    /// The activation's `this`, or the field of it a path reads (an atom and its cache site).
    This {
        path: Option<(Atom, u16)>,
    },
    /// `undefined`: a known function is called with no receiver.
    Undefined,
    /// The object a construction's plan allocates.
    Allocated,
    /// The base a read met, whose accessor the call is (a getter's receiver): a value, not an
    /// operand, which the frame holds (`CallFrame::call_base`).
    Base,
}

/// The static operands of a call instruction: its callee, receiver and arguments, and where its
/// result goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Invocation {
    pub callee: Callee,
    pub receiver: Receiver,
    pub arguments: Arguments,
    pub result: Register,
    /// Whether the call's completion is its activation's: the call returns its callee's value.
    pub returns: bool,
    /// Whether the window's last argument is the caller's `arguments`, which the activation keeps
    /// as values (`CallForwardingArguments`).
    pub forwards: bool,
}

/// What a tier fixes around its calls: the registers its code holds, whether it completes its
/// activations by status (a call may return its callee's completion), whether its call reads the
/// values a forwarding call keeps, and whether its VM call reads the forms beyond a register
/// window (a known function, a method site).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CallFacts {
    pub registers: u16,
    pub activates: bool,
    pub forwarding: bool,
    pub forms: bool,
}

impl CallFacts {
    /// Whether the tier holds `register`.
    pub(crate) const fn holds(self, register: Register) -> bool {
        register.raw() < self.registers
    }
}

impl Invocation {
    #[cfg(not(stencil_build))]
    /// The operands of `instruction`, read with the tables of `context`; `None` for any form no
    /// row runs: an eval, which the host decides, a super construction, and an array of arguments.
    #[inline(always)]
    pub fn of(instruction: WideInstruction, context: DecodeContext<'_>) -> Option<Self> {
        let (callee, receiver, arguments) = Self::operands(instruction, context)?;
        matches!(instruction.result_flags(), 0 | RETURN_REGISTER).then(|| Self {
            callee,
            receiver,
            arguments,
            result: instruction.result_register(),
            returns: instruction.returns_from_frame(),
            forwards: matches!(CallForm::of(instruction), Some(CallForm::Forwarding)),
        })
    }

    #[cfg(not(stencil_build))]
    #[inline(always)]
    fn operands(
        instruction: WideInstruction,
        context: DecodeContext<'_>,
    ) -> Option<(Callee, Receiver, Arguments)> {
        match CallForm::of(instruction)? {
            CallForm::Plain | CallForm::Forwarding => Self::call(instruction),
            CallForm::Known => Some(Self::known(instruction)),
            CallForm::Method => Self::method(instruction, context),
            CallForm::Construct => Self::construction(instruction),
            CallForm::Array | CallForm::Spread | CallForm::Rest | CallForm::Super => None,
        }
    }

    #[cfg(not(stencil_build))]
    /// A call through registers: the callee, receiver and a window of arguments; `None` for an
    /// eval, which the host decides.
    #[inline(always)]
    fn call(instruction: WideInstruction) -> Option<(Callee, Receiver, Arguments)> {
        let imm = instruction.imm();
        (!instruction.direct_eval() && !instruction.parameter_eval()).then(|| {
            (
                Callee::Register(instruction.register_b()),
                Receiver::Register(instruction.register_c()),
                Arguments::Window {
                    first: ImmediateLayout::call_window_base(imm),
                    count: ImmediateLayout::argument_count(imm),
                },
            )
        })
    }

    #[cfg(not(stencil_build))]
    /// A call of a function the record names: no receiver, the window the record names.
    fn known(instruction: WideInstruction) -> (Callee, Receiver, Arguments) {
        let window = instruction.call_window();
        (
            Callee::Known(instruction.known_function_index()),
            Receiver::Undefined,
            Arguments::Window {
                first: window.base,
                count: window.count,
            },
        )
    }

    #[cfg(not(stencil_build))]
    /// A construction with its arguments in registers; `None` for `super(...)` and an array of arguments.
    fn construction(instruction: WideInstruction) -> Option<(Callee, Receiver, Arguments)> {
        match instruction.construct_arguments() {
            ConstructArguments::Registers(window) if !instruction.is_super_construct() => Some((
                Callee::Register(instruction.register_b()),
                Receiver::Allocated,
                Arguments::Window {
                    first: window.base,
                    count: window.count,
                },
            )),
            ConstructArguments::Registers { .. } | ConstructArguments::Array { .. } => None,
        }
    }

    #[cfg(not(stencil_build))]
    /// A method call: the receiver and the method atom come from the method site, the arguments
    /// from its call record.
    fn method(
        instruction: WideInstruction,
        context: DecodeContext<'_>,
    ) -> Option<(Callee, Receiver, Arguments)> {
        let index = instruction.method_site_index();
        let site = context.method_site(index)?;
        let receiver = match instruction.op().method_receiver() {
            MethodReceiver::Register => Receiver::Register(instruction.register_b()),
            MethodReceiver::This => Receiver::This {
                path: site.receiver_path.get(),
            },
            MethodReceiver::Other => return None,
        };
        Some((
            Callee::Method {
                atom: site.atom,
                site: u32::try_from(index).ok()?,
            },
            receiver,
            Arguments::List(RegisterList {
                start: site.argument_start,
                count: site.argument_count,
            }),
        ))
    }

    /// Whether the call allocates its callee's receiver (a construction) instead of binding the
    /// `this` of a receiver.
    #[inline]
    pub fn constructs(&self) -> bool {
        self.receiver == Receiver::Allocated
    }

    /// The first register past the call's window (`Arguments::window_end`).
    pub fn window_end(&self) -> u32 {
        self.arguments.window_end()
    }

    /// Whether the call's operands are all registers of the caller's file: a register callee and
    /// receiver and a window, the form the VM's register call reads.
    fn in_registers(&self) -> bool {
        matches!(self.callee, Callee::Register(_))
            && matches!(self.receiver, Receiver::Register(_) | Receiver::Allocated)
            && matches!(self.arguments, Arguments::Window { .. })
    }

    /// Whether `facts` holds every register the call names outside its arguments: the callee's
    /// and the receiver's where they are registers, and the result.
    fn names_held(&self, facts: CallFacts) -> bool {
        let held =
            |register: Option<Register>| register.is_none_or(|register| facts.holds(register));
        let callee = match self.callee {
            Callee::Register(register) => Some(register),
            Callee::Known { .. } | Callee::Method { .. } => None,
        };
        let receiver = match self.receiver {
            Receiver::Register(register) => Some(register),
            Receiver::This { .. } | Receiver::Undefined { .. } | Receiver::Allocated { .. } |
            Receiver::Base { .. } => None,
        };
        held(callee) && held(receiver) && facts.holds(self.result)
    }

    /// Whether a tier of `facts` lowers the call: it completes by status, holds the registers
    /// the call names and its whole window, reads a forwarding call's kept values if the call
    /// forwards, and reads the call's form.
    pub(crate) fn admits(&self, facts: CallFacts) -> bool {
        facts.activates
            && (facts.forwarding || !self.forwards)
            && (facts.forms || self.in_registers())
            && self.window_end() <= u32::from(facts.registers)
            && self.names_held(facts)
    }
}

/// The form a call-family record makes, for every record of the family: also the ones with no
/// staged operation (a direct or parameter eval, whose callee the host decides; a construction
/// over an array of arguments). Where a record decodes, its operation has the same form
/// (`Invocation`, `Operation::SpreadCall`, `Operation::SuperCall`); a tier that asks what kind of
/// call a record is asks this, not the opcode.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CallForm {
    /// A call through a callee register and a receiver register, over a window of arguments.
    Plain,
    /// A call of a function the record names.
    Known,
    /// A method call through a method site.
    Method,
    /// A call that passes the activation's `arguments` as its last argument.
    Forwarding,
    /// A construction, allocating its receiver.
    Construct,
    /// A call whose one argument register holds the array to apply.
    Array,
    /// A call whose one argument register holds the iterable to spread.
    Spread,
    /// A call whose one argument register holds a rest view.
    Rest,
    /// `super(...)`.
    Super,
}

#[cfg(not(stencil_build))]
impl CallForm {
    /// The form of the call-family record `instruction`, whatever its result flags; `None` for a
    /// record of no call family.
    #[inline]
    pub fn of(instruction: WideInstruction) -> Option<Self> {
        Some(match instruction.op() {
            Op::Call => Self::Plain,
            Op::CallForwardingArguments => Self::Forwarding,
            Op::CallKnown => Self::Known,
            Op::CallMethod | Op::CallThisMethod => Self::Method,
            Op::Construct if instruction.is_super_construct() => Self::Super,
            Op::Construct => Self::Construct,
            Op::CallArray => Self::Array,
            Op::CallSpread => Self::Spread,
            Op::CallRest => Self::Rest,
            inert_ops!() => return None,
        })
    }
}

#[cfg(not(stencil_build))]
mod inert;
#[cfg(not(stencil_build))]
use inert::inert_ops;

#[cfg(test)]
mod tests;
