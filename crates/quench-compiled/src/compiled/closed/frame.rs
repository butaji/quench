//! The register frame of a closed function (`ClosedFrame`): its homes, plans and residue, the operand and slot reads
//! the row answers come from, and the global and call answers (`GlobalFrame`, `CallFrame`).
use super::*;
use super::calls::{Called, Emitters};
use quench_runtime::staged::optic::{CellLens, Lens};
use quench_runtime::bytecode::Atom;
use super::tagged;

/// The word a write of representation `from` leaves in an environment cell of place `held`, decided by the two proofs:
/// the operand's (`from`) and the cell's (`write.rep`). An int32 into a cell the solve proves an int32 widens to the
/// binary64 its place keeps; an absent word a binary64 place takes is its Number-or-undefined; any other word is as it is.
fn enter(stage: &mut Emit<'_, '_>, value: ir::Value, from: Rep, held: staged::sealed::Held, write: CellWrite) -> ir::Value {
    use staged::proofs::ClosedRep::{Byte, Float64, Int32, MaybeByte, MaybeNumber, Optional, Static, Tagged, Word};
    match (held, from, write.rep) {
        (staged::sealed::Held::Float64, Rep::Tagged, _) => tagged::unbox_float(stage.builder, value),
        (staged::sealed::Held::Float64, _, Some(Int32)) => widened(stage, value, held),
        (staged::sealed::Held::Float64, Rep::Word | Rep::Optional | Rep::Static, _) => {
            closed_code::maybe_of_absent(stage.builder, value)
        }
        (staged::sealed::Held::Float64, _, Some(Float64 | Optional | MaybeNumber | Word | Byte | MaybeByte | Static | Tagged) | None)
        | (staged::sealed::Held::Int32 | staged::sealed::Held::Word | staged::sealed::Held::Optional | staged::sealed::Held::Byte, _, _) => {
            value
        }
    }
}

/// The register frame of a closed function (`staged::Frame` over `Emit`): its registers the caller's
/// homes, its facts their representations, Static. A row that reads a register no word holds marks
/// the frame `residue`.
pub(super) struct ClosedFrame<'h, 'p, H: Homes> {
    pub(super) homes: &'h mut H,
    pub(super) miss: ir::Block,
    pub(super) residue: bool,
    /// The plans the running instruction reads, borrowed: a property query hands out `Copy` handles to them.
    pub(super) plans: &'p ClosedPlans,
    /// The call the row decoded, handed to the caller (`CallFrame::call_helper`): its call site, or the raise of its
    /// edge test (`guarded_call`).
    pub(super) called: Option<Called>,
    /// The program's constants, which a constant operand names.
    pub(super) context: DecodeContext<'h>,
    /// The caller's host edges (the image's support imports, `EdgeEmitter`) and direct calls (`CallEmitter`).
    pub(super) emitters: Emitters<'h>,
}

impl<H: Homes> ClosedFrame<'_, '_, H> {
    /// The element of the words at `array` at the int32 `key`, read at `place` past that element's address.
    pub(super) fn keyed_read(
        &mut self,
        stage: &mut Emit<'_, '_>,
        array: ir::Value,
        key: Operand,
        place: staged::sealed::Place,
    ) -> Option<ir::Value> {
        let (index, Rep::Int32) = self.operand(stage, key)? else {
            return None;
        };
        let address = staged::sealed::element(stage, array, index);
        Some(place.element_lens().get(stage, address))
    }

    /// `operand`'s word and representation: a register's from its home, a constant's by its value.
    pub(super) fn operand(
        &mut self,
        stage: &mut Emit<'_, '_>,
        operand: Operand,
    ) -> Option<(ir::Value, Rep)> {
        if let Some(index) = operand.constant_index()
            && let Some(constant) = self
                .context
                .constant_at
                .and_then(|at| at(usize::from(index)))
        {
            return Some(staged::Frame::constant(self, stage, constant))
                .filter(|(_, rep)| *rep != Rep::Static);
        }
        self.homes.read(stage.builder, operand)
    }
    /// Whether `operand` is a direct object or `null` by its type: a register the frame types so, or a constant
    /// `null`. A constant `undefined` is another word, which a loose equality reads as `null`
    /// (`staged::compare::loosely_nullish`), so its compare is no words' identity.
    pub(super) fn object_or_null(&self, operand: Operand) -> bool {
        if let Some(index) = operand.constant_index() {
            return self
                .context
                .constant_at
                .and_then(|at| at(usize::from(index)))
                .is_some_and(|constant| constant.value.is_null());
        }
        let Some(register) = operand.register_index() else {
            return false;
        };
        self.homes.proven_type(register).is_some_and(|ty| {
            ty.is_subtype(quench_runtime::typed_ir::Type::DIRECT_OBJECT_FAMILY)
                || ty.is_subtype(quench_runtime::typed_ir::Type::NULLABLE_DIRECT_OBJECT)
        })
    }
    /// The cell `at` names (`SlotAt::Sealed`): its lens, the record it starts from, and its write (`None` for a read).
    fn slot_cell(&self, at: SlotAt) -> Option<(CellLens, ir::Value, Option<CellWrite>)> {
        let SlotAt::Sealed {
            record,
            links,
            place,
            write,
        } = at
        else {
            return None;
        };
        Some((CellLens { links, place }, record, write))
    }
    /// The planned environment slot's value: its word at its place, or nothing for one the build holds whole.
    pub(super) fn slot_read(&mut self, stage: &mut Emit<'_, '_>) -> Option<(ir::Value, Rep)> {
        let at = self.plans.slot?;
        self.read_at(stage, at)
    }
    /// The value at `at`: its word at its place, or nothing for one the build holds whole.
    fn read_at(&mut self, stage: &mut Emit<'_, '_>, at: SlotAt) -> Option<(ir::Value, Rep)> {
        if let SlotAt::Known = at {
            return Some((stage.constant(0), Rep::Static));
        }
        let (cell, record, _) = self.slot_cell(at)?;
        let word = cell.get(stage, record);
        let rep = held_rep(cell.place.held);
        Some((byte_of(stage.builder, word, rep), rep))
    }
    /// Writes `value`, of representation `from` (the operand's proven one), to the planned environment slot. The value
    /// enters the cell by the two proofs (`enter`), and is stored with the proof its cell write carries.
    pub(super) fn slot_write(&mut self, stage: &mut Emit<'_, '_>, value: ir::Value, from: Rep) -> Option<()> {
        let at = self.plans.slot?;
        if let SlotAt::Known = at {
            return Some(());
        }
        let (cell, record, write) = self.slot_cell(at)?;
        let write = write?;
        let value = enter(stage, value, from, cell.place.held, write);
        let proof = self.plans.proofs.mint(write.store);
        cell.put(stage, record, quench_facts::held::StoredValue::with(value, proof));
        Some(())
    }
    /// The word of a register a row reads, or residue (and a placeholder) where no word holds it.
    pub(super) fn word(&mut self, stage: &mut Emit<'_, '_>, register: Register) -> ir::Value {
        self.word_rep(stage, register).0
    }
    /// The word of a register a row reads with the representation the read gives it, or residue (and a placeholder)
    /// where no word holds it.
    pub(super) fn word_rep(&mut self, stage: &mut Emit<'_, '_>, register: Register) -> (ir::Value, Rep) {
        match self.operand(stage, Operand::register(register)) {
            Some(read) => read,
            None => {
                self.residue = true;
                (stage.constant(0), Rep::Static)
            }
        }
    }

    /// Stores `word` at the element of a stepped access: its address is `step`'s, at the int32 `step.index`.
    pub(super) fn stepped_store(
        &mut self,
        stage: &mut Emit<'_, '_>,
        step: StepAt,
        place: staged::sealed::Place,
        value: quench_facts::held::StoredValue<ir::Value>,
    ) -> Option<ir::Value> {
        let address = self.stepped_address(stage, step)?;
        let word = value.word();
        place.element_lens().put(stage, address, value);
        Some(word)
    }

    /// The address of a stepped access's element: `step`'s, at the int32 `step.index`, widened by zero-extension where
    /// it is non-negative and by sign-extension otherwise.
    pub(super) fn stepped_address(
        &mut self,
        stage: &mut Emit<'_, '_>,
        step: StepAt,
    ) -> Option<ir::Value> {
        let (index, Rep::Int32) = self.operand(stage, Operand::register(step.index))? else {
            return None;
        };
        Some(match step.non_negative {
            true => staged::sealed::element(stage, step.address, index),
            false => staged::sealed::element_signed(stage, step.address, index),
        })
    }
}

impl<H: Homes> staged::GlobalFrame<Emit<'_, '_>> for ClosedFrame<'_, '_, H> {
    /// A name the caller proved unbound (`ClosedPlans::unbound`); any other is no fact here.
    fn global_binding(&mut self, _proof: &EmitProof) -> staged::GlobalBinding {
        match self.plans.unbound {
            Some(_) => staged::GlobalBinding::Unbound,
            None => staged::GlobalBinding::Dynamic,
        }
    }
    /// The unbound name's ReferenceError is the record the caller built (`ClosedPlans::unbound`).
    fn global_unbound(
        &mut self,
        stage: &mut Emit<'_, '_>,
        destination: Register,
        _atom: Atom,
    ) -> Option<()> {
        let error = self.plans.unbound?;
        self.homes
            .write(stage.builder, destination, error, Rep::Word);
        Some(())
    }
}
impl<H: Homes> staged::CallFrame<Emit<'_, '_>> for ClosedFrame<'_, '_, H> {
    const CALL_FORMS: staged::plan::CallForms = staged::plan::CallForms::Helper;
    /// A closed call has no VM to run it: the row emits the solve's edge test of the call (`guarded_call`), and the
    /// call the plan names is emitted in the row (`direct_call`, `made_call`).
    fn call_helper(
        &mut self,
        stage: &mut Emit<'_, '_>,
        site: &staged::Invocation,
        _direct: Option<ir::Value>,
    ) -> Option<ir::Value> {
        if !self.plans.call {
            return None;
        }
        if self.plans.clock || self.plans.line {
            return self.host_call(stage, site);
        }
        if self.plans.text.is_some() {
            let (word, rep) = self.host_word(stage)?;
            self.homes.write(stage.builder, site.result, word, rep);
            return Some(word);
        }
        let (math, choice, recognize) = match self.homes.row() {
            Some(row) => (row.math(), row.choice(), row.recognize()),
            None => (None, None, None),
        };
        if let Some((call, first, second)) = math {
            let (word, rep) = staged::call_native::math_from_frame(stage, self, call, first, second)?;
            self.homes.write(stage.builder, site.result, word, rep);
            return Some(word);
        }
        if let Some(choice) = choice {
            return self.select_literal(stage, site.result, choice);
        }
        if let Some((source, grammar)) = recognize {
            let (text, Rep::Word) = self.operand(stage, Operand::register(source))? else {
                return None;
            };
            let present = grammar.recognizes(stage, text);
            self.homes.write(stage.builder, site.result, present, Rep::Byte);
            return Some(present);
        }
        self.called = Some(self.guarded_call(stage, site)?);
        Some(stage.constant(0))
    }
}

impl<H: Homes> ClosedFrame<'_, '_, H> {
    /// Materialize only the two result words and the discriminating address.
    fn select_literal(
        &mut self,
        stage: &mut Emit<'_, '_>,
        result: Register,
        choice: staged::proofs::LiteralChoice,
    ) -> Option<ir::Value> {
        let (input, Rep::Word) = self.operand(stage, Operand::register(choice.source))? else {
            return None;
        };
        let literal = self.homes.string_address(stage.builder, choice.literal)?;
        let rep = Rep::from(choice.held);
        let [equal, other] = choice.results.map(|value| {
            let (word, from) = immediate(stage.builder, value)?;
            convert(stage.builder, word, from, rep).ok()
        });
        let word = choice.select(stage, input, literal, [equal?, other?]);
        self.homes.write(stage.builder, result, word, rep);
        Some(word)
    }
}
