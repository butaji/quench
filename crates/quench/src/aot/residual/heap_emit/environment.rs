//! The environment records of a residual function (`heap_emit`): a function that keeps one allocates its words at entry
//! (its maker's record, then each slot a closure captures), and an environment-local row reads or writes the slot's place
//! through the links it walks from this function's record.
use super::super::emit::{Emitter, Held};
use super::super::kinds::{self, Val};
use super::super::lower::Key;
use quench_layers::engine::closed::{self, SlotAt};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{Traits, WideInstruction};
use quench_runtime::staged::machine::{Binary, MachineScalar};
use quench_runtime::staged::sealed;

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

impl Emitter<'_, '_> {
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
                words * super::super::heap::FIELD_BYTES,
                self.module.pointer,
            );
        }
        let var = self.vars.get(self.b, Key::Record);
        self.b.use_var(var)
    }

    /// `bytes` for an environment record, aligned to `closed_code::CLOSURE_RECORD_ALIGN`, so a closure set's word holds
    /// its tag in the address's low bits: a collected cell of a size class of that multiple is (its page's cells lie
    /// side by side from the page's start), and a region's bump, which keeps words, is aligned up past one more word.
    fn aligned_record(&mut self, bytes: usize) -> ir::Value {
        const ALIGN: usize = code::CLOSURE_RECORD_ALIGN as usize;
        if !self.kinds.regions.function {
            return self.arena_object(bytes.next_multiple_of(ALIGN), |word| word == 0);
        }
        let bumped = self.arena_object(bytes + ALIGN - super::super::heap::FIELD_BYTES, |word| {
            word == 0
        });
        let machine = code::scalar_machine(self.b);
        let raised = machine.raw_binary_imm(Binary::Add, bumped, code::CLOSURE_TAG_MASK);
        machine.raw_binary_imm(Binary::And, raised, !code::CLOSURE_TAG_MASK)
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
        let record = self.aligned_record(words * super::super::heap::FIELD_BYTES);
        let maker = match bound {
            true => {
                let var = self.vars.get(self.b, Key::Environment);
                self.b.use_var(var)
            }
            false => code::constant(self.b, self.module.pointer, 0),
        };
        closed::field_write(
            self.b,
            record,
            sealed::Place::word(0, sealed::Held::Word),
            maker,
        );
        let var = self.vars.get(self.b, Key::Record);
        self.b.def_var(var, record);
        // A parameter its closures capture starts in the record (`kinds::unhomed`).
        let function = self
            .module
            .program
            .function(self.module.analysis.bodies.origin(self.index));
        for argument in kinds::unhomed(function) {
            self.record_parameter(record, usize::from(argument))?;
        }
        Ok(())
    }

    /// Writes parameter `argument` into `record` at its slot's place, where the slot holds it: a parameter a closure
    /// captures and the slot's kind holds (`Facts::env`); a parameter no value reached, or a slot a store fills whole,
    /// writes nothing.
    fn record_parameter(&mut self, record: ir::Value, argument: usize) -> Result<(), String> {
        let facts = &self.module.analysis.facts;
        let (Some(param), Some(slot)) = (
            self.kinds.params.get(argument).cloned(),
            facts
                .env
                .get(self.index as usize)
                .and_then(|locals| locals.get(argument))
                .cloned(),
        ) else {
            return Ok(());
        };
        if slot.whole() || param == Val::Unset {
            return Ok(());
        }
        let place = super::super::object_emit::place(
            (1 + argument) * super::super::heap::FIELD_BYTES,
            &slot,
        )?;
        let word = match (
            self.read(self.registers + argument, &param),
            slot.held_rank(),
        ) {
            (Held::Number(value, from), Some(rank)) => self.widen(value, from, rank),
            (Held::Pointer(value), None) => value,
            _ => return Err(format!("a parameter of {param:?} in a slot of {slot:?}")),
        };
        closed::field_write(self.b, record, place, word);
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
        let place =
            super::super::object_emit::place((1 + slot) * super::super::heap::FIELD_BYTES, &kind)?;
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
