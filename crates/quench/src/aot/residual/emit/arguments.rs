//! The arguments of one residual function: the saved parameters an argument read selects among.
use super::*;

impl Emitter<'_, '_> {
    /// `arguments[index]` where the kinds bound the index within the count: the table of the parameters the entry saved
    /// (`save_argument`), selected by the index (`code::chosen`). The parameters share one held shape.
    pub(in crate::aot::residual) fn argument_get(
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
        let shape = helds
            .first()
            .copied()
            .ok_or("an argument read of a function with no arguments")?;
        let table = helds
            .iter()
            .map(|held| same_shape(shape, *held))
            .collect::<Option<Vec<ir::Value>>>()
            .ok_or("arguments of no one held shape")?;
        let chosen = code::chosen(self.b, index, &table);
        match shape {
            Held::Number(_, rank) => Ok(Held::Number(chosen, rank)),
            Held::Pointer(_) => Ok(Held::Pointer(chosen)),
            _ => Err("an argument read of no word".into()),
        }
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
            (None, true) => (Key::Argument(slot, lower::POINTER_ELEMENT), None),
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
