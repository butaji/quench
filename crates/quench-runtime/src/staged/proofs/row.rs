//! One row's decided facts, sealed. `ClosedWorld::row` is the only maker of a `RowFacts`: it borrows the row the solve
//! proves, and answers each question the lowering asks with a typed value. Its fields are private, so a caller reads
//! what this module decides from the solve (a type, an effect target, a fitted slot), never the solve's registers or
//! demands themselves.
use super::{Effect, LiteralChoice, RepResult, Slot, Snapshot};
use crate::bytecode::Register;
use crate::staged::call_native::MathCall;
use quench_facts::held::StoredProof;
use crate::staged::host_rows::Grammar;
use quench_facts::ids::TextId;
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

/// The decided facts of one row (`ClosedWorld::row`). Sealed: the fields are private and only the closed world builds one. Linear.
#[must_use]
#[derive(Debug)]
pub struct RowFacts<'a> {
    row: &'a Snapshot,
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

impl<'a> RowFacts<'a> {
    /// The facts of a row the solve reached.
    pub(in crate::staged) fn of(row: &'a Snapshot) -> Self {
        Self { row }
    }

    /// The type register `register` has before the row, where the solve proves one.
    pub fn proven_type(&self, register: Register) -> Option<Type> {
        self.row.slots.get(register.index()).map(|slot| slot.ty)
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
    pub fn effect(&self) -> Option<Effect> {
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
        match self.row.slots.get(register.index()) {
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

/// A binding or value carried wholly by the solve. Only the solver can
/// establish this, and a call never qualifies merely by its result.
#[derive(Debug)]
pub struct StaticResult(());

impl super::Proofs<'_> {
    /// A plain opening has no runtime slot. For a transfer, check the
    /// definition on its normal edge or the value entering a binding store.
    pub fn static_result(
        &self,
        set: &crate::staged::program_set::ProgramSet<'_>,
        function: u32,
        pc: usize,
        instruction: crate::bytecode::WideInstruction,
    ) -> Result<Option<StaticResult>, super::RepRefusal> {
        if instruction.op().makes_script_call() {
            return Ok(None);
        }
        if let Some(slot) = self.open_at(function, pc) {
            let Some(source) = self.source_of(function) else { return Ok(None) };
            let (program, local) = set.function(source);
            let plain = program.function(local as usize).plain_local(program, usize::from(slot));
            return Ok(plain.then_some(StaticResult(())));
        }
        Ok(self
            .transfer_is_static(function, pc, instruction)?
            .then_some(StaticResult(())))
    }

    /// Whether the transfer at `pc` of `function` holds a value the solve proves static: a binding, a resolved
    /// field, or a value, literal or proved row whose defined register is static.
    #[cfg_attr(stencil_build, inline(always))]
    fn transfer_is_static(
        &self,
        function: u32,
        pc: usize,
        instruction: crate::bytecode::WideInstruction,
    ) -> Result<bool, super::RepRefusal> {
        use crate::bytecode::{Decoder, FieldLayout, InstructionField};
        if !self.transfers_tracked_value(function, pc, instruction) {
            return Ok(false);
        }
        let binding = matches!(instruction.op().staged(), Some(Decoder::Names | Decoder::Local));
        let rep = if let Some(register) = instruction.defined_register() {
            self.rep_normal(function, pc, instruction, register)?
        } else if binding && instruction.op().field_layout(InstructionField::A) == FieldLayout::Register {
            self.rep_at(function, pc, instruction.register_a())?
        } else {
            None
        };
        Ok(rep == Some(super::ClosedRep::Static))
    }

    /// Whether the instruction at `pc` of `function` is a transfer `transfer_is_static` classifies: a binding, a
    /// resolved own-field read, or a value, literal or proved row.
    #[cfg_attr(stencil_build, inline(always))]
    fn transfers_tracked_value(&self, function: u32, pc: usize, instruction: crate::bytecode::WideInstruction) -> bool {
        use crate::bytecode::Decoder;
        let family = instruction.op().staged();
        let binding = matches!(family, Some(Decoder::Names | Decoder::Local));
        // A key resolved to an own field has the same storage proof whether
        // it arrived through a named access or an indexed access.
        let field = matches!(
            self.effect(function, pc),
            Some(Effect::Field { access: super::Access::Read(..), .. })
        );
        binding || field || matches!(family, Some(Decoder::Value | Decoder::Literal | Decoder::Proved))
    }
}
