//! The second result of a call, as a slot. A `TakeFirst` row reads it: a constant when the callee's
//! extras are constant, else the joined slot its return rows give, so no read is ANY where it is known.
use super::*;

impl Flow<'_> {
    /// The joined second result of the return at `pc`. A return without a second result has bottom.
    pub(super) fn result_extra(&self, pc: usize) -> Slot {
        let instruction = self.code[pc];
        if instruction.returns_no_values()
            || !instruction.returns_from_frame()
            || !super::super::super::makes_call(instruction.op())
        {
            return Slot::UNSET;
        }
        self.call_extra(pc)
    }

    /// The joined second result of the call at `pc`: its callee's summary (`Calls::extra_results`), or the window
    /// slot its row returns. Bottom while the callee is pending, and unknown where no summary exists.
    pub(super) fn call_extra(&self, pc: usize) -> Slot {
        if !super::super::super::makes_call(self.code[pc].op()) {
            return Slot::ANY;
        }
        let Some((_, _, calls)) = self.program.as_ref() else {
            return Slot::ANY;
        };
        let Some(row) = &self.before[pc] else {
            return Slot::ANY;
        };
        match row.effect {
            Some(Effect::Direct(body)) => calls.extra_results[body as usize],
            Some(Effect::Super(_) | Effect::SuperError(_)) => Slot::UNSET,
            Some(Effect::Callee(slot)) if slot == Slot::UNSET => Slot::UNSET,
            effect => match effect.and_then(Effect::normal_results) {
                Some(NormalResults::One) => Slot::UNSET,
                Some(NormalResults::Window(second)) => row.slots[second.index()],
                Some(NormalResults::Line) | None => Slot::ANY,
            },
        }
    }

    pub(super) fn write_first(&mut self, frame: &mut AbstractFrame, result: Register, slot: Slot) {
        frame.write(&mut **self.stage.get_mut(), result, slot.value, slot.ty);
    }

    /// Writes the constant the extra `extra` names to `result`, and returns the effect that reconstructs it.
    pub(super) fn first_constant(&mut self, frame: &mut AbstractFrame, result: Register, extra: Extra) -> Effect {
        let (effect, constant) = extra.constant();
        let (value, ty) = crate::staged::abstract_frame::constant_word(constant);
        frame.write(&mut **self.stage.get_mut(), result, value, ty);
        effect
    }
}
