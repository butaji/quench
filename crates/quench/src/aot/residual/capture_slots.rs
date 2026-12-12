//! The environment slots a capture row reads or writes (`closed::SlotAt`), and the converted word a capture store
//! hands its row: a closure stored into a closure set is the set's tag (`Emitter::conform`), as the set's reads expect.
use super::emit::{Emitter, Held};
use super::heap;
use super::kinds::{self, Val};
use quench_layers::engine::closed::Rep;
use quench_layers::engine::closed_code::ir;
use quench_runtime::bytecode::{Traits, WideInstruction};

impl Emitter<'_, '_> {
    /// The environment slot `instruction` reads or writes as (function, slot, links): a capture's target scope
    /// and slot, or a shared record's own local. `None` for any other row.
    pub(super) fn env_slot(
        &self,
        instruction: WideInstruction,
    ) -> Result<Option<(u32, usize, u16)>, String> {
        let traits = instruction.op().traits();
        let facts = &self.module.analysis.facts;
        if traits.has(Traits::CAPTURE_LOAD) || traits.has(Traits::CAPTURE_STORE) {
            let scopes = heap::scopes(facts, self.index, instruction.capture_depth());
            let Some(target) = scopes.last().copied() else {
                return Err("a capture of no known environment".into());
            };
            Ok(Some((
                target,
                usize::from(instruction.capture_slot()),
                instruction.capture_depth(),
            )))
        } else if (traits.has(Traits::ENV_LOCAL_ACCESS) || traits.has(Traits::ENV_LOCAL_LOAD))
            && facts.is_boxed(self.index)
        {
            let slot = usize::from(quench_runtime::staged::window_slot(instruction.imm()));
            Ok(Some((self.index, slot, 0)))
        } else {
            Ok(None)
        }
    }

    /// The kind an environment slot holds (`heap::Facts::env`), `Unset` where no store has filled it.
    pub(super) fn env_kind(&self, function: u32, slot: usize) -> Val {
        self.module
            .analysis
            .facts
            .env
            .get(function as usize)
            .and_then(|locals| locals.get(slot))
            .cloned()
            .unwrap_or(Val::Unset)
    }

    /// The converted word of a row's register (`Registers::converted`): a capture store's closure-set word
    /// (`converted_capture`), an element store's string value or dynamic word (`converted_element`), else a field
    /// store's form (`converted_store`), an indexed store's whose key names a field (`named_key`) alike.
    pub(super) fn converted_row(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<(usize, ir::Value, Rep)>, String> {
        if instruction.op().stores_element() {
            let Some(atom) = self.named_key(state, instruction)? else {
                return self.converted_element(state, instruction);
            };
            let target = kinds::register(state, instruction.register_b())?;
            return self.converted_write(state, (&target, atom), instruction.register_a());
        }
        let traits = instruction.op().traits();
        match traits.has(Traits::CAPTURE_STORE) || traits.has(Traits::ENV_LOCAL_STORE) {
            true => self.converted_capture(state, instruction),
            false => self.converted_store(state, instruction),
        }
    }

    /// The word an element store writes for the value its register holds in another form than the array's values: a
    /// string value for a string in another form (a text, bytes, a concatenation) in an array of string values, a
    /// dynamic word for a value of another kind in an array of dynamic words (`Emitter::boxed`); any other value keeps
    /// its own word.
    fn converted_element(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<(usize, ir::Value, Rep)>, String> {
        let value = kinds::register(state, instruction.register_a())?;
        let facts = &self.module.analysis.facts;
        let values = match kinds::register(state, instruction.register_b())? {
            Val::Array(function, pc) => facts.values((function, pc)),
            Val::Arrays(sites) => facts.values(super::union::union_site(facts, &sites.get())?),
            _ => return Ok(None),
        };
        let slot = usize::from(instruction.register_a());
        Ok(self
            .converted_word_of(slot, &value, &values)?
            .map(|word| (slot, word, Rep::Word)))
    }

    /// The word a store into a place of `place`'s kind writes for the value of kind `value` at `slot`, where the place
    /// holds it in another form: a dynamic word for a value of another kind (`Emitter::boxed`), a string value for a
    /// string in another form (a text, bytes, a concatenation); `None` where the place holds it as the register does.
    fn converted_word_of(
        &mut self,
        slot: usize,
        value: &Val,
        place: &Val,
    ) -> Result<Option<ir::Value>, String> {
        Ok(Some(match place {
            Val::Dynamic(..) if !matches!(value, Val::Dynamic(..)) => {
                self.boxed_slot(slot, value)?
            }
            place if value.string() && *value != Val::Str && place.string_value() => {
                let held = self.read(slot, value);
                super::print::string(self, held, value)?
            }
            _ => return Ok(None),
        }))
    }

    /// The word a capture store writes for the value its register holds in another form than the slot's: into a
    /// closure-set slot (`Val::Closures`) for a closure, bound closure or `null`, the set's tagged word
    /// (`Emitter::conform`); a dynamic word or a string value (`converted_word_of`).
    /// Any other value keeps its own word.
    fn converted_capture(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<(usize, ir::Value, Rep)>, String> {
        let Some((function, slot, _)) = self.env_slot(instruction)? else {
            return Ok(None);
        };
        let slot_kind = self.env_kind(function, slot);
        let register = usize::from(instruction.register_a());
        let value = kinds::register(state, instruction.register_a())?;
        if let Some(word) = self.converted_word_of(register, &value, &slot_kind)? {
            return Ok(Some((register, word, Rep::Word)));
        }
        if !matches!(slot_kind, Val::Closures(..))
            || !matches!(value, Val::Closure(_) | Val::Bound(_) | Val::Null)
        {
            return Ok(None);
        }
        let held = self.read(register, &value);
        match self.conform(held, &value, &slot_kind)? {
            Held::Pointer(word) => Ok(Some((register, word, Rep::Word))),
            _ => Err(format!(
                "a closure stored to a closure set of function {} held no word",
                self.index
            )),
        }
    }
}
