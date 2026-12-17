//! Effects proved by running one staged row.
use super::{Operand, Register, Slot};
use crate::bytecode::Atom;
use quench_facts::ids::TextId;

/// The value an always-raising row throws, which decides the kinds it joins into its handlers (`Flow::raised_kinds`).
#[derive(Clone, Copy, Debug)]
pub enum Raised {
    /// The value the register holds before the row: `error`'s message, or `assert`'s message.
    Value(Register),
    /// The assertion text, which `assert` raises when it has no message.
    Text,
    /// Nil, which `error` raises with no argument.
    Nil,
}

/// The operation a row delegated to the abstract frame. Calls are realized by the
/// flow driver. Named accesses carry the actual receiver, including local bases.
#[derive(Clone, Copy, Debug)]
pub enum Effect {
    /// The operation always raises and has no normal result, throwing the value `Raised` names.
    Abrupt(Raised),
    /// A fresh clock sample still held in a record until all uses are known.
    TimeRecord(Slot),
    /// A fixed fresh view until all consumers have been checked.
    FreshView(crate::staged::abstract_stage::Site),
    /// A fresh zero backing retained within one activation.
    LocalBytes {
        backing: crate::staged::abstract_stage::Site,
        bytes: u32,
    },
    /// A typed access whose entire index range is inside that backing.
    LocalElement(crate::staged::abstract_objects::ViewAccess),
    /// `assert(source, message?)` whose first argument's truthiness is not decided. Its result is `source`, narrowed
    /// to its truthy part; where `source` is falsy the row throws `message` (or the assertion text) as a raise does.
    /// The result window's second position is `message` when one is passed.
    Assert {
        source: Register,
        message: Option<Register>,
    },
    /// The row only transports a time value or uses its numeric conversion.
    TimeValue,
    /// The record has no remaining observers. Preserve the clock read.
    Clock,
    /// A pure call or read has this immediate result.
    Constant(crate::Value),
    /// Pure numeric operation with a known identity and residual operands.
    Math {
        call: crate::staged::call_native::MathCall,
        first: Register,
        second: Option<Register>,
    },
    /// The input belongs to a closed set of literals with two possible results.
    Choice(LiteralChoice),
    /// The host conversion is pure and returns one number or nil. The
    /// numeric subtype and the payload are still observable.
    ParseNumber {
        source: Register,
        grammar: &'static crate::staged::host_rows::NumberGrammar,
    },
    /// The missing arm writes a numeric literal to this same destination.
    NumberOr {
        source: Register,
        row: crate::staged::host_rows::NumberOr,
    },
    /// An aligned initial counter replaces a prefix whose reduction is the identity.
    Align(super::super::abstract_program::AlignedStart),
    /// A pure call projected to one exact integer addition.
    Sum(super::super::abstract_program::ExactSum),
    /// An unobserved induction variable permits counting trips alone.
    Trips(crate::staged::counted_loop::Trips),
    /// The sole consumer observes success and discards the numeric payload.
    Recognize {
        source: Register,
        grammar: &'static crate::staged::host_rows::Grammar,
    },
    /// The row's effects are discharged and its result aliases this register.
    Alias(Register),
    /// A return window with at least two positions. The remaining
    /// results can disappear only once every observer is accounted for.
    ReturnWindow {
        primary: WindowValue,
        second: WindowValue,
    },
    /// An allocation or metadata update held entirely in the abstract store.
    Virtual,
    /// Consume the first extra result or nil. The payload may be
    /// unknown, but the operation always returns exactly one word.
    TakeFirst(Register),
    /// A transient argument array whose only use applies this window.
    /// None while a callee's result count is still pending.
    Pack(Option<crate::staged::Arguments>),
    /// The branch direction, after applying the instruction's polarity.
    Branch(bool),
    /// Both operands are private, hook-free tables or the same nil sentinel.
    TableIdentity,
    /// A consumed predicate has the integer encoding zero or one.
    Predicate(Register),
    /// The ordinary literal pool holds this immutable read.
    Literal(TextId),
    Input(crate::staged::abstract_host::Input),
    /// Conversion and formatting of primitives, without user callbacks.
    TextNumber(Operand),
    Concatenate([TextPart; 2]),
    Call(crate::staged::Invocation, Option<Register>),
    /// A fresh record with no initial contents. Its layout belongs to
    /// the allocation site, even when the successor joins other records.
    EmptyRecord(crate::staged::abstract_stage::Site),
    /// An operand or result window is still bottom. Neither exit is
    /// executable until the producer publishes a value and wakes this row.
    PendingCall,
    /// The actual callee read by the call row, including a method lookup.
    Callee(Slot),
    /// The residual body selected by the staged call, including its division.
    Direct(u32),
    /// A `super(...)` construction of the running derived constructor, before the flow realizes it (`realize_super`):
    /// the parent is called with the frame's `this` and the construction answers `this`.
    SuperCall(crate::staged::Invocation),
    /// The realized `super(...)` whose parent is the one closed body `Super`, entered with `this` as receiver.
    Super(u32),
    /// The realized `super(...)` of an Error base: `this` is the one site tagged an Error record, which holds the message.
    SuperError(crate::staged::abstract_stage::Site),
    /// The host row proved that this call only writes a line.
    Line,
    /// A local dead-zone marker, elidable only under the plain-local proof.
    Open(u16),
    /// An environment cell the program enters only once.
    Environment {
        slot: u16,
        value: Slot,
        write: bool,
    },
    Field {
        base: Slot,
        atom: Atom,
        access: Access,
    },
    /// A fresh array literal (`Allocation::Array`, `ArrayOf`), or an `Array` construction with a dense
    /// length, held at its site. A literal's definitions follow as `Element` stores; a construction's
    /// elements are holes, `undefined` until stored. Either's element place is the storage's.
    Allocated(crate::staged::abstract_stage::Site),
    /// An indexed access of `base`'s elements. `bounded`: the key's int32 lies within the records' fixed
    /// elements, so the access is one word of them (`Abstract::within_elements`). `write` is the value an
    /// element store or a literal's definition stores; `None` for a read.
    Element {
        base: Slot,
        bounded: bool,
        write: Option<Slot>,
    },
}

#[derive(Clone, Copy, Debug)]
pub enum TextPart {
    Text(Operand),
    Number(Operand),
    /// A Number-or-undefined: its Number's text, or `undefined`'s where it holds `undefined`.
    MaybeNumber(Operand),
}

#[derive(Clone, Copy, Debug)]
pub enum Access {
    /// A field's layout must also represent what an unwritten read can observe.
    Read(Register, Option<crate::staged::closed_numbers::NumberHeld>),
    Store(Register),
}

/// The exact pool index identifies one input. Every remaining literal
/// yields the same alternative. Dynamic text has no such proof.
#[derive(Clone, Copy, Debug)]
pub struct LiteralChoice {
    pub source: Register,
    pub literal: TextId,
    pub results: [crate::Value; 2],
    pub held: crate::staged::closed_numbers::NumberHeld,
}

impl LiteralChoice {
    pub fn select<S: crate::staged::Stage>(
        self,
        stage: &mut S,
        input: S::Word,
        literal: S::Word,
        [equal, other]: [S::Word; 2],
    ) -> S::Word {
        let same = stage.eq(input, literal);
        stage.select(same, equal, other)
    }
}

/// A returned position either forwards an input or is known from the row.
#[derive(Clone, Copy, Debug)]
pub enum WindowValue {
    Register(Register),
    Known(crate::staged::abstract_flow::Extra),
}

impl WindowValue {
    pub(in crate::staged) fn effect(self) -> Effect {
        match self {
            Self::Register(reg) => Effect::Alias(reg),
            Self::Known(extra) => extra.constant().0,
        }
    }

    pub(in crate::staged) fn read(self, slots: &super::Registers) -> Slot {
        match self {
            Self::Register(reg) => slots[reg.index()],
            Self::Known(extra) => {
                let (value, ty) = super::constant_word(extra.constant().1);
                Slot { value, ty }
            }
        }
    }
}

/// Only resolved, non-throwing rows enter this set. A line writer
/// guarantees normal completion without claiming a specific result count.
pub(in crate::staged) enum NormalResults {
    One,
    Window(WindowValue),
    Line,
}

impl Effect {
    pub(in crate::staged) fn normal_results(self) -> Option<NormalResults> {
        Some(match self {
            Effect::Line => NormalResults::Line,
            Effect::ReturnWindow { second, .. } => NormalResults::Window(second),
            Effect::Assert { message: Some(second), .. } => NormalResults::Window(WindowValue::Register(second)),
            Effect::Assert { message: None, .. } => NormalResults::One,
            Effect::LocalBytes { .. }
            | Effect::LocalElement(_)
            | Effect::Virtual
            | Effect::TakeFirst(_)
            | Effect::Alias(_)
            | Effect::Sum(_)
            | Effect::Constant(_)
            | Effect::Choice(_)
            | Effect::NumberOr { .. }
            | Effect::ParseNumber { .. }
            | Effect::Recognize { .. }
            | Effect::Literal(_)
            | Effect::Math { .. }
            | Effect::FreshView(_) => NormalResults::One,
            _ => return None,
        })
    }
}
