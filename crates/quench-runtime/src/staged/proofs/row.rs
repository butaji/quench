//! One row's decided facts, sealed. `Proofs::row` is the only maker of a `RowFacts`: it owns a copy of the row the solve
//! proves, and answers each question the lowering asks with a typed value. Its fields are private, so a caller reads
//! what this module decides from the solve (a type, an effect target, a fitted slot), never the solve's registers or
//! demands themselves.
use super::{Effect, LiteralChoice, RepResult, Slot, Snapshot};
use crate::bytecode::Register;
use crate::staged::call_native::MathCall;
use crate::staged::lifetime::StoredProof;
use crate::staged::host_rows::Grammar;
use crate::staged::program_set::TextId;
use crate::typed_ir::{IntRange, Reals, Type};

/// How a register's slot is read as the home of a class (`RowFacts::guided`): an int32 or a binary64 home reads the
/// Number its proof names in that form, a wrapped sum reads its low 32 bits, and any other home reads the slot as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Int32,
    Float64,
    Other,
    Wrapped,
}

/// The decided facts of one row (`Proofs::row`). Sealed: the fields are private and only `Proofs` builds one. Linear.
#[must_use]
#[derive(Debug)]
pub struct RowFacts {
    row: Snapshot,
}

/// An environment cell a row reads or writes, with the representation the solve proves its value takes
/// (`Effect::Environment`), and for a write the proof its value may live in the cell's home (`store`). Built only by
/// `Proofs::environment_at`.
#[must_use]
#[derive(Debug)]
pub struct EnvironmentCell {
    slot: u16,
    rep: RepResult,
    write: bool,
    store: Option<StoredProof>,
}

impl EnvironmentCell {
    /// The cell of a row the solve reads, with the representation its value takes; a write carries its `store` proof.
    pub(super) fn new(slot: u16, rep: RepResult, write: bool, store: Option<StoredProof>) -> Self {
        Self { slot, rep, write, store }
    }

    /// The proof a write's value may be held in the cell's home (`None` for a read, or a write the rule refuses). Spends
    /// the cell's proof.
    pub fn store(self) -> Option<StoredProof> {
        self.store
    }

    /// The cell's environment slot.
    pub fn slot(&self) -> u16 {
        self.slot
    }

    /// The representation the solve proves the cell's value takes: `Ok(None)` where no path reaches it, `Err` where no one
    /// word holds it.
    pub fn rep(&self) -> RepResult {
        self.rep
    }

    /// Whether the row writes the cell (rather than reads it).
    pub fn write(&self) -> bool {
        self.write
    }
}

impl RowFacts {
    /// The facts of a row the solve reached.
    pub(super) fn of(row: &Snapshot) -> Self {
        Self { row: row.clone() }
    }

    /// The type register `register` has before the row, where the solve proves one.
    pub fn proven_type(&self, register: Register) -> Option<Type> {
        self.row.slots.get(usize::from(register)).map(|slot| slot.ty)
    }

    /// Whether the row returns a value on some path.
    pub fn returns(&self) -> bool {
        self.row.returned.is_some()
    }

    /// The immediate value the row's call decided (`Effect::Constant`).
    pub fn constant(&self) -> Option<crate::Value> {
        match self.row.effect? {
            Effect::Constant(value) => Some(value),
            _ => None,
        }
    }

    /// The text the row's literal read names (`Effect::Literal`).
    pub fn literal(&self) -> Option<TextId> {
        match self.row.effect? {
            Effect::Literal(index) => Some(index),
            _ => None,
        }
    }

    /// The pure numeric call the row decided, with its operands (`Effect::Math`).
    pub fn math(&self) -> Option<(MathCall, Register, Option<Register>)> {
        match self.row.effect? {
            Effect::Math { call, first, second } => Some((call, first, second)),
            _ => None,
        }
    }

    /// The closed literal choice the row decided (`Effect::Choice`).
    pub fn choice(&self) -> Option<LiteralChoice> {
        match self.row.effect? {
            Effect::Choice(choice) => Some(choice),
            _ => None,
        }
    }

    /// The grammar the row decided, and the source register it recognizes (`Effect::Recognize`).
    pub fn recognize(&self) -> Option<(Register, &'static Grammar)> {
        match self.row.effect? {
            Effect::Recognize { source, grammar, .. } => Some((source, grammar)),
            _ => None,
        }
    }

    /// The effect the row decided, for the staged rows' own rewrites (`Operation::projected`).
    pub(crate) fn effect(&self) -> Option<Effect> {
        self.row.effect
    }

    /// The applied arguments the row's window proves (`Operation::projected`).
    pub(crate) fn arguments(&self) -> Option<crate::staged::Arguments> {
        self.row.arguments
    }

    /// The slot register `register` is read as, fitted to the home class `fit` names. The staged rows read their facts
    /// through it. A register no path reaches reads as the class's own unconstrained slot.
    pub fn guided(&self, register: Register, fit: Fit) -> Slot {
        if fit == Fit::Wrapped {
            return Slot::of_ints(IntRange::FULL);
        }
        match self.row.slots.get(usize::from(register)) {
            Some(&slot) if slot != Slot::UNSET => fitted(slot, fit),
            _ => unreached(fit),
        }
    }
}

/// The slot a home of class `fit` reads from a register no path reaches.
fn unreached(fit: Fit) -> Slot {
    match fit {
        Fit::Int32 => Slot::of_ints(IntRange::FULL),
        Fit::Float64 => Slot::of_reals(Reals::ANY),
        Fit::Other | Fit::Wrapped => Slot::of_type(Type::ANY),
    }
}

/// `slot` as a home of class `fit` holds it: an int32 a binary64 home keeps is that Number.
fn fitted(slot: Slot, fit: Fit) -> Slot {
    match (fit, slot.ty.int_range()) {
        (Fit::Float64, Some(range)) => Slot::of_reals(Reals::of_ints(range)),
        // An int32 is what both its type and its word prove: a branch's refinement may narrow one alone.
        (Fit::Int32, Some(range)) => Slot::of_ints(range.intersect(slot.value.ints).unwrap_or(range)),
        // A Number the solve proved integral within int32 is the int32 its home holds.
        (Fit::Int32, None) => slot.value.reals().int32().map_or(slot, Slot::of_ints),
        _ => slot,
    }
}
