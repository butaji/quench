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
            && facts.boxed.get(self.index as usize) == Some(&true)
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
    /// (`converted_capture`), else a field store's form (`converted_store`).
    pub(super) fn converted_row(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<(usize, ir::Value, Rep)>, String> {
        match instruction.op().traits().has(Traits::CAPTURE_STORE) {
            true => self.converted_capture(state, instruction),
            false => self.converted_store(state, instruction),
        }
    }

    /// The word a capture store writes into a closure-set slot (`Val::Closures`) for the closure, bound closure or
    /// `null` its register holds: the set's tagged word (`Emitter::conform`). Any other value keeps its own word.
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
