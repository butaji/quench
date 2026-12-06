//! The layout of a residual function's records: an object's field places, the static records of closures, `Math` and
//! the intrinsics, the environment records of the functions that share their locals, and the slots a row reads through them.
use super::*;

impl Emitter<'_, '_> {
    /// The byte offset and kind of field `atom` of an object of kind `object` (one class, or a union whose classes
    /// keep it at one place).
    pub(in crate::aot::residual) fn field_of(
        &self,
        object: &Val,
        atom: u32,
    ) -> Result<(usize, Val), String> {
        let classes: Vec<u32> = match object {
            Val::Union(classes, _) => classes.get().to_vec(),
            object => vec![object.class().ok_or("a field of no object")?],
        };
        // A decline names the field.
        self.module
            .analysis
            .field_place(&classes, atom)
            .map_err(|error| {
                format!(
                    "{error} (`{}`)",
                    self.module.program.atoms.get(atom as usize).unwrap_or("?")
                )
            })
    }

    /// Where own field `atom` of closure `function` is in the closure's static record (`statics`): its place where
    /// its kind is a word; `None` where it is a value the build holds whole (a text, a closure), whose stores and
    /// reads fold.
    pub(super) fn static_place(
        &self,
        function: u32,
        atom: u32,
    ) -> Result<Option<sealed::Place>, String> {
        let (index, kind) = self
            .module
            .analysis
            .facts
            .static_field(function, atom)
            .ok_or("a field no store wrote (a closure's, or an intrinsic of Math)")?;
        if kind.whole() {
            return Ok(None);
        }
        super::object_emit::place(index * super::heap::FIELD_BYTES, kind).map(Some)
    }

    /// The address of closure `function`'s static record, which holds its own fields (`heap::Facts::statics`) a
    /// word each, where `instruction` is a named field step whose base is that closure: the base's word for
    /// the row (`Homes::read`).
    pub(in crate::aot::residual) fn statics(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<(usize, ir::Value)>, String> {
        if instruction.op().staged() != Some(Decoder::Property) {
            return Ok(None);
        }
        let Some(base) = self.static_base(instruction) else {
            return Ok(None);
        };
        let Some(function) = self
            .module
            .analysis
            .facts
            .record(state.get(base).ok_or("a base past the frame")?)
        else {
            return Ok(None);
        };
        let fields = self
            .module
            .analysis
            .facts
            .statics
            .get(function as usize)
            .map_or(0, Vec::len);
        let record = self.data.cell(
            self.b,
            function,
            fields * super::heap::FIELD_BYTES,
            self.module.pointer,
        );
        Ok(Some((base, record)))
    }

    /// The home of a named step's base: a register, or a local past the registers (a fused local read). A step with no
    /// base register of its own names the field store's register, if it has one.
    fn static_base(&self, instruction: WideInstruction) -> Option<usize> {
        match super::heap::field_lookup_if_role(instruction) {
            Some(FieldLookup::Atom { base, .. }) => {
                base.register_index().map(usize::from).or_else(|| {
                    base.local_index()
                        .map(|slot| self.registers + usize::from(slot))
                })
            }
            _ => instruction.field_store_register().map(usize::from),
        }
    }

    /// The address of the environment record `function` keeps: the entry's static one, or the one this function
    /// allocated at its entry (`environment_record`).
    pub(in crate::aot::residual) fn record_of(&mut self, function: u32) -> ir::Value {
        if function == self.module.analysis.facts.entry {
            let facts = &self.module.analysis.facts;
            let words = 1 + facts.env.get(function as usize).map_or(0, Vec::len);
            let key = facts.statics.len() as u32;
            return self.data.cell(
                self.b,
                key,
                words * super::heap::FIELD_BYTES,
                self.module.pointer,
            );
        }
        let var = self.vars.get(self.b, Key::Record);
        self.b.use_var(var)
    }

    /// The function's environment record, where it keeps one (`Facts::records`): its words (the maker's record,
    /// then each slot) from the arena, the first its maker's record where it is a bound closure, else 0.
    pub(in crate::aot::residual) fn environment_record(&mut self) -> Result<(), String> {
        let facts = &self.module.analysis.facts;
        if !facts.records(self.index) {
            return Ok(());
        }
        let words = 1 + facts.env.get(self.index as usize).map_or(0, Vec::len);
        let bound = facts.bound(self.index);
        let record = self.arena_object(words * super::heap::FIELD_BYTES, 1);
        let maker = match bound {
            true => {
                let var = self.vars.get(self.b, Key::Environment);
                self.b.use_var(var)
            }
            false => code::constant(self.b, self.module.pointer, 0),
        };
        quench_layers::engine::closed::field_write(
            self.b,
            record,
            sealed::Place::word(0, sealed::Held::Word),
            maker,
        );
        let var = self.vars.get(self.b, Key::Record);
        self.b.def_var(var, record);
        self.capture_parameters(record)
    }

    /// Stores each parameter its closures capture into its slot of `record`, the environment record this function
    /// allocated at its entry.
    fn capture_parameters(&mut self, record: ir::Value) -> Result<(), String> {
        // A parameter its closures capture starts in the record (`kinds::unhomed`).
        let function = self
            .module
            .program
            .function(self.module.analysis.bodies.origin(self.index));
        for argument in kinds::unhomed(function) {
            let argument = usize::from(argument);
            let facts = &self.module.analysis.facts;
            let (Some(param), Some(slot)) = (
                self.kinds.params.get(argument).cloned(),
                facts
                    .env
                    .get(self.index as usize)
                    .and_then(|locals| locals.get(argument))
                    .cloned(),
            ) else {
                continue;
            };
            if slot.whole() || param == Val::Unset {
                continue;
            }
            let place =
                super::object_emit::place((1 + argument) * super::heap::FIELD_BYTES, &slot)?;
            let word = match (
                self.read(self.registers + argument, &param),
                slot.held_rank(),
            ) {
                (Held::Number(value, from), Some(rank)) => self.widen(value, from, rank),
                (Held::Pointer(value), None) => value,
                _ => return Err(format!("a parameter of {param:?} in a slot of {slot:?}")),
            };
            quench_layers::engine::closed::field_write(self.b, record, place, word);
        }
        Ok(())
    }

    /// The environment slot an environment-local row of a function that shares its locals, or a capture row,
    /// reads or writes (`closed::SlotAt`): the slot's place in its record (word 0 links the maker's record), out
    /// as many links as the capture's depth from this closure's maker's record; `Known` for a slot every store
    /// fills with a value the build holds whole; `None` for any other row.
    pub(super) fn slot_plan(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<SlotAt>, String> {
        let traits = instruction.op().traits();
        let Some((function, slot, links)) = self.env_slot(instruction)? else {
            return Ok(None);
        };
        let kind = self.env_kind(function, slot);
        if kind.whole() {
            return Ok(Some(SlotAt::Known));
        }
        let place = super::object_emit::place((1 + slot) * super::heap::FIELD_BYTES, &kind)?;
        let stores = traits.has(Traits::CAPTURE_STORE) || traits.has(Traits::STORES_LOCAL_SLOT);
        let stored = match stores {
            true => kinds::register(state, instruction.register_a())?.held_rank(),
            false => None,
        };
        let widen = slot_widen(stored, kind.held_rank(), &kind)?;
        let (record, links) = self.slot_record(function, links);
        Ok(Some(SlotAt::Sealed {
            record,
            links,
            place,
            widen,
        }))
    }

    /// The record an environment slot's row reads or writes through, and the links it walks from it: the entry's
    /// record is static, with no links to walk; this function's own record stands where no link is walked.
    fn slot_record(&mut self, function: u32, links: u16) -> (ir::Value, u16) {
        match function == self.module.analysis.facts.entry {
            true => (self.record_of(function), 0),
            false if links == 0 && function == self.index => (self.record_of(function), 0),
            false => {
                let var = self.vars.get(self.b, Key::Environment);
                (self.b.use_var(var), links)
            }
        }
    }
}

/// Whether a store of a value held at rank `stored` into an environment slot of `kind` widens it: an int32 widens to
/// the slot's word (`closed::widened`), an int32-or-absent word is no binary64's and cannot be stored there.
fn slot_widen(stored: Option<u8>, slot: Option<u8>, kind: &Val) -> Result<bool, String> {
    Ok(match (stored, slot) {
        (Some(from), Some(to)) if from == to => false,
        (Some(kinds::RANK_INT32), Some(_)) => true,
        (Some(kinds::RANK_OPTIONAL), Some(_)) => {
            return Err(format!(
                "an int32-or-absent value stored to a slot of {kind:?}"
            ));
        }
        _ => false,
    })
}
