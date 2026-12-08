//! The function's arguments: the saved parameters read by index, and forwarded calls of `apply`.
use super::super::kinds::{Argc, Val, RANK_INT32};
use super::super::lower::Key;
use super::{Emitter, Held};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::{Operand, RegisterWindow, WideInstruction};

impl<'a, 'f> Emitter<'a, 'f> {
    /// `f.apply(t, arguments)` (`ops::forwarding_call`): `f`'s call with `t`, the window's first register, as `this`
    /// and the function's own arguments, its saved parameters at its count.
    pub(super) fn forwarded(
        &mut self,
        pc: usize,
        state: &[Val],
        function: u32,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let function = self.module.analysis.bodies.callee(self.index, pc, function);
        let Some(count) = self
            .kinds
            .forwarded_count(&self.module.analysis.bodies, function)
        else {
            return Err("a forwarding call of a function no single count reaches".into());
        };
        let this = self.receiver_word(state, window.base);
        self.call_passing(
            state,
            function,
            (None, this),
            super::super::call_emit::Passed::Forwarded(count),
        )
    }

    /// `arguments[index]` where the kinds bound the index within the count: the table of the parameters the entry saved
    /// (`save_argument`), selected by the index (`code::chosen`). The parameters share one held shape.
    pub(super) fn argument_get(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Held, String> {
        let Argc::Count(count) = self.kinds.argc else {
            return Err("an argument read of a function no single count reaches".into());
        };
        // An index the analysis holds as one int (an unrolled loop's counter): the argument it names, read directly.
        if let Some(slot) =
            static_index(state, instruction.operand_b()).filter(|slot| *slot < count)
        {
            return self.argument_held(slot);
        }
        let (Held::Number(index, RANK_INT32), _) = self.operand(state, instruction.operand_b())?
        else {
            return Err("an argument index that is no int32".into());
        };
        let helds = (0..count)
            .map(|slot| self.argument_held(slot))
            .collect::<Result<Vec<_>, _>>()?;
        self.chosen_argument(index, helds)
    }

    /// `arguments[index]` of the parameters `helds`: the one the index selects among words of one shape, else among
    /// their dynamic words (`boxed_argument`).
    pub(super) fn chosen_argument(
        &mut self,
        index: ir::Value,
        helds: Vec<Held>,
    ) -> Result<Held, String> {
        let shape = helds
            .first()
            .copied()
            .ok_or("an argument read of a function with no arguments")?;
        let Some(table) = helds
            .iter()
            .map(|held| same_shape(shape, *held))
            .collect::<Option<Vec<ir::Value>>>()
        else {
            return self.boxed_argument(index, helds);
        };
        let chosen = code::chosen(self.b, index, &table);
        match shape {
            Held::Number(_, rank) => Ok(Held::Number(chosen, rank)),
            Held::Pointer(_) => Ok(Held::Pointer(chosen)),
            _ => Err("an argument read of no word".into()),
        }
    }

    /// `arguments[index]` of parameters held in different shapes (`helds`), which the read's kind joins into a dynamic
    /// word: each boxed (`Emitter::boxed`), the word selected by the index.
    pub(super) fn boxed_argument(
        &mut self,
        index: ir::Value,
        helds: Vec<Held>,
    ) -> Result<Held, String> {
        let kinds = self.kinds.params.clone();
        let table = helds
            .into_iter()
            .zip(kinds.iter())
            .map(|(held, kind)| self.boxed(held, kind))
            .collect::<Result<Vec<ir::Value>, String>>()?;
        Ok(Held::Pointer(code::chosen(self.b, index, &table)))
    }

    /// The saved parameter at positional argument `slot`, as its held value.
    pub(in crate::aot::residual) fn argument_held(&mut self, slot: usize) -> Result<Held, String> {
        let kind = self
            .kinds
            .params
            .get(slot)
            .ok_or("an argument past the parameters")?;
        // A text constant is known to its kind, as a text load is (`operand`'s `Held::Known`).
        if matches!(kind, Val::Text(_)) {
            return Ok(Held::Known);
        }
        if kind.held_pair() && kind.held_rank().is_none() && !kind.is_pointer() {
            let bytes = self.vars.get(self.b, Key::ArgumentBytes(slot));
            let length = self.vars.get(self.b, Key::ArgumentLength(slot));
            return Ok(Held::Bytes(self.b.use_var(bytes), self.b.use_var(length)));
        }
        let (key, rank) = match (kind.held_rank(), kind.is_pointer()) {
            (Some(rank), _) => (Key::Argument(slot, rank), Some(rank)),
            (None, true) => (
                Key::Argument(slot, super::super::lower::POINTER_ELEMENT),
                None,
            ),
            _ => return Err("an argument of no word".into()),
        };
        let var = self.vars.get(self.b, key);
        let value = self.b.use_var(var);
        Ok(match rank {
            Some(rank) => Held::Number(value, rank),
            None => Held::Pointer(value),
        })
    }
}

/// The word of `held` where it has `shape`'s held shape: a number of the same rank, or a pointer.
fn same_shape(shape: Held, held: Held) -> Option<ir::Value> {
    match (shape, held) {
        (Held::Number(_, rank), Held::Number(value, other)) if rank == other => Some(value),
        (Held::Pointer(_), Held::Pointer(value)) => Some(value),
        _ => None,
    }
}

/// The index an operand holds as one int in `state` (the analysis's singleton of it), if it does.
fn static_index(state: &[Val], operand: Operand) -> Option<usize> {
    let register = operand.register_index()?;
    match state.get(usize::from(register))? {
        Val::Int(range) if range.min == range.max => usize::try_from(range.min).ok(),
        _ => None,
    }
}
