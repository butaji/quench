//! The register frame of a closed function (`ClosedFrame`): its homes, plans and residue, the operand and slot reads
//! the row answers come from, and the global and call answers (`GlobalFrame`, `CallFrame`).
use super::*;

/// The register frame of a closed function (`staged::Frame` over `Emit`): its registers the caller's
/// homes, its facts their representations, Static. A row that reads a register no word holds marks
/// the frame `residue`.
pub(super) struct ClosedFrame<'h, H: Homes> {
    pub(super) homes: &'h mut H,
    pub(super) miss: ir::Block,
    pub(super) residue: bool,
    pub(super) plans: ClosedPlans,
    /// The call site the row decoded and handed to the caller (`CallFrame::call_helper`).
    pub(super) called: Option<staged::Invocation>,
    /// The program's constants, which a constant operand names.
    pub(super) context: DecodeContext<'h>,
}

impl<H: Homes> ClosedFrame<'_, H> {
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
        Some(staged::sealed::read_element(stage, address, place))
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
    /// The record holding `at` (`SlotAt::Sealed`), out `links` parent links, and its place.
    fn slot_record(
        &mut self,
        stage: &mut Emit<'_, '_>,
        at: SlotAt,
    ) -> Option<(ir::Value, staged::sealed::Place, bool)> {
        let SlotAt::Sealed {
            record,
            links,
            place,
            widen,
        } = at
        else {
            return None;
        };
        let parent = staged::sealed::Place::word(0, staged::sealed::Held::Word);
        let mut record = record;
        for _ in 0..links {
            record = staged::sealed::read(stage, record, parent);
        }
        Some((record, place, widen))
    }
    /// The planned environment slot's value: its word at its place, or nothing for one the build holds whole.
    pub(super) fn slot_read(&mut self, stage: &mut Emit<'_, '_>) -> Option<(ir::Value, Rep)> {
        let at = self.plans.slot?;
        self.read_at(stage, at)
    }
    /// The value of the import the row reads: the exporter's cell it is planned at (`ClosedPlans::import`).
    pub(super) fn import_read(&mut self, stage: &mut Emit<'_, '_>) -> Option<(ir::Value, Rep)> {
        let at = self.plans.import?;
        self.read_at(stage, at)
    }
    /// The value at `at`: its word at its place, or nothing for one the build holds whole.
    fn read_at(&mut self, stage: &mut Emit<'_, '_>, at: SlotAt) -> Option<(ir::Value, Rep)> {
        if let SlotAt::Known = at {
            return Some((stage.constant(0), Rep::Static));
        }
        let (record, place, _) = self.slot_record(stage, at)?;
        let word = staged::sealed::read(stage, record, place);
        let rep = held_rep(place.held);
        Some((byte_of(stage.builder, word, rep), rep))
    }
    /// Writes `value` to the planned environment slot, widened where its place holds a binary64. A word a binary64 slot
    /// takes is `undefined`'s (the slot's join admits no other word), which it holds as its Number-or-undefined binary64.
    pub(super) fn slot_write(&mut self, stage: &mut Emit<'_, '_>, value: ir::Value) -> Option<()> {
        let at = self.plans.slot?;
        if let SlotAt::Known = at {
            return Some(());
        }
        let (record, place, widen) = self.slot_record(stage, at)?;
        let word = stage.builder.func().dfg.value_type(value) == ir::types::I64;
        let value = match place.held {
            _ if widen => widened(stage, value, place.held),
            staged::sealed::Held::Float64 if word => closed_code::maybe_of_absent(stage.builder, value),
            _ => value,
        };
        staged::sealed::write(stage, record, place, value);
        Some(())
    }
    /// The word of a register a row reads, or residue (and a placeholder) where no word holds it.
    pub(super) fn word(&mut self, stage: &mut Emit<'_, '_>, register: Register) -> ir::Value {
        match self.operand(stage, Operand::register(register)) {
            Some((word, _)) => word,
            None => {
                self.residue = true;
                stage.constant(0)
            }
        }
    }

    /// Stores `word` at the element of a stepped access: its address is `step`'s, at the int32 `step.index`.
    pub(super) fn stepped_store(
        &mut self,
        stage: &mut Emit<'_, '_>,
        step: StepAt,
        place: staged::sealed::Place,
        word: ir::Value,
    ) -> Option<ir::Value> {
        let address = self.stepped_address(stage, step)?;
        staged::sealed::write_element(stage, address, place, word);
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

impl<H: Homes> staged::GlobalFrame<Emit<'_, '_>> for ClosedFrame<'_, H> {
    /// A name the caller proved unbound (`ClosedPlans::unbound`); any other is no fact here.
    fn global_binding(&mut self, _proof: EmitProof) -> staged::GlobalBinding {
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
        _atom: u32,
    ) -> Option<()> {
        let error = self.plans.unbound?;
        self.homes
            .write(stage.builder, destination, error, Rep::Word);
        Some(())
    }
}
impl<H: Homes> staged::CallFrame<Emit<'_, '_>> for ClosedFrame<'_, H> {
    const NATIVE_CALLEES: bool = false;
    const THIS_PATHS: bool = false;
    const METHOD_CALLEES: bool = false;
    /// A closed call has no VM to run it: the row's decoded site goes to the caller, which calls the
    /// closed function (or host edge) its facts name (`Stepped::Call`).
    fn call_helper(
        &mut self,
        stage: &mut Emit<'_, '_>,
        site: &staged::Invocation,
        _direct: Option<ir::Value>,
    ) -> Option<ir::Value> {
        if !self.plans.call {
            return None;
        }
        use staged::abstract_frame::Effect;
        match self.homes.snapshot().and_then(|row| row.effect) {
            Some(Effect::Choice(choice)) => return self.select_literal(stage, site.result, choice),
            Some(Effect::Recognize { source, grammar, .. }) => {
                let (text, Rep::Word) = self.operand(stage, Operand::register(source))? else {
                    return None;
                };
                let present = grammar.recognizes(stage, text);
                self.homes.write(stage.builder, site.result, present, Rep::Byte);
                return Some(present);
            }
            _ => {}
        }
        self.called = Some(*site);
        Some(stage.constant(0))
    }
}

impl<H: Homes> ClosedFrame<'_, H> {
    /// Materialize only the two result words and the discriminating address.
    fn select_literal(
        &mut self,
        stage: &mut Emit<'_, '_>,
        result: Register,
        choice: staged::abstract_frame::LiteralChoice,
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
