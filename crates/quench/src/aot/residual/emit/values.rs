//! The values a residual instruction reads and defines: an operand's code and kind, the saved
//! parameters an argument read selects, a concatenation's captured pieces, and the text of an error.
use super::*;

impl Emitter<'_, '_> {
    /// An operand's code and kind: a register's variable, or a constant.
    pub(in crate::aot::residual) fn operand(
        &mut self,
        state: &[Val],
        operand: Operand,
    ) -> Result<(Held, Val), String> {
        let cx = self.context();
        let kind = kinds::operand(&cx, state, operand)?;
        if operand.kind() == Some(OperandKind::Register) {
            let register = usize::from(
                operand
                    .register_index()
                    .ok_or("a register operand without its register")?,
            );
            return Ok((self.read(register, &kind), kind));
        }
        let number = ops::constant_number(&cx, operand);
        Ok((
            match (&kind, number) {
                (kind, Some(number)) if kind.held_rank() == Some(RANK_INT32) => Held::Number(
                    code::constant(self.b, types::I32, i64::from(number as i32)),
                    RANK_INT32,
                ),
                (Val::Number | Val::Real(..), Some(number)) => {
                    Held::Number(code::number(self.b, number), RANK_NUMBER)
                }
                (Val::Null, _) => self.null(),
                _ => Held::Known,
            },
            kind,
        ))
    }

    /// The value a non-call instruction defines.
    pub(super) fn value(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Held, String> {
        Ok(match instruction.op() {
            // A Number row its kinds did not plan (an update of a non-number) has no hand form.
            _ if Operation::<u64, ()>::number_of(instruction).is_some() => {
                return Err("a Number row of no numbers".into());
            }
            _ if meaning_residual::is_arguments_length_opcode(instruction) => {
                let Argc::Count(count) = self.kinds.argc else {
                    return Err("an arguments length of a function no single count reaches".into());
                };
                Held::Number(code::constant(self.b, types::I32, count as i64), RANK_INT32)
            }
            _ if meaning_residual::is_argument_get_opcode(instruction) => {
                self.argument_get(state, instruction)?
            }
            _ => Held::Known,
        })
    }

    /// `arguments[index]` where the kinds bound the index within the count: the table of the parameters the entry saved
    /// (`save_argument`), selected by the index (`code::chosen`). The parameters share one held shape.
    fn argument_get(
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

    /// Captures `held`, of kind `kind`, as the piece `side` of the concatenation at `pc`: an error as its text
    /// (`error_text`).
    pub(in crate::aot::residual) fn capture(&mut self, pc: u32, side: u8, held: Held, kind: &Val) {
        let held = match (held, kind) {
            (Held::Pointer(error), Val::Failure) => self.error_text(error),
            // A string value's text: its bytes past its length word.
            (Held::Pointer(string), Val::Str) => {
                let length = quench_layers::engine::closed::field_read(
                    self.b,
                    string,
                    sealed::Place::word(0, sealed::Held::Word),
                );
                Held::Bytes(code::string_bytes(self.b, string), length)
            }
            (held, _) => held,
        };
        match held {
            Held::Number(value, rank) => {
                let var = self.vars.get(self.b, Key::Piece(pc, side, rank));
                self.b.def_var(var, value);
            }
            Held::Bytes(bytes, length) => {
                let (bytes_var, length_var) = (
                    self.vars.get(self.b, Key::PieceBytes(pc, side)),
                    self.vars.get(self.b, Key::PieceLength(pc, side)),
                );
                self.b.def_var(bytes_var, bytes);
                self.b.def_var(length_var, length);
            }
            Held::Known | Held::Pointer(_) | Held::Boolean(_) => {}
        }
    }

    /// `Error.prototype.toString` of the error record `error` (`unwind::ERROR_WORDS`): its class's name, then `": "`
    /// and its message where it has one, built by the text rows into arena bytes.
    pub(in crate::aot::residual) fn error_text(&mut self, error: ir::Value) -> Held {
        let pointer = self.module.pointer;
        let words =
            std::array::from_fn::<_, { super::super::host::unwind::ERROR_WORDS }, _>(|at| {
                let word = sealed::Place::word(at, sealed::Held::Word);
                quench_layers::engine::closed::field_read(self.b, error, word)
            });
        let [class, message, length] = words;
        let names = super::super::host::unwind::ERROR_NAMES;
        let name_bytes: Vec<ir::Value> = names
            .iter()
            .map(|name| self.data.address(self.b, name.as_bytes().to_vec(), pointer))
            .collect();
        let name_lengths: Vec<ir::Value> = names
            .iter()
            .map(|name| code::constant(self.b, pointer, name.len() as i64))
            .collect();
        let (name, name_length) = (
            code::chosen(self.b, class, &name_bytes),
            code::chosen(self.b, class, &name_lengths),
        );
        let separator_text = b": ";
        let separator = self.data.address(self.b, separator_text.to_vec(), pointer);
        let none = code::constant(self.b, pointer, 0);
        let separator_width = code::constant(self.b, pointer, separator_text.len() as i64);
        let separator_length = code::nonzero_or(self.b, length, separator_width, none);
        self.edge_call(Edge::TextBegin, &[]);
        self.edge_call(Edge::TextBytes, &[name, name_length]);
        self.edge_call(Edge::TextBytes, &[separator, separator_length]);
        self.edge_call(Edge::TextBytes, &[message, length]);
        let length_at = self.length_slot();
        let bytes = self.edge_call(Edge::TextEnd, &[length_at])[0];
        Held::Bytes(bytes, code::slot_word(self.b, pointer, length_at))
    }

    pub(in crate::aot::residual) fn piece(&mut self, key: Key) -> ir::Value {
        let var = self.vars.get(self.b, key);
        self.b.use_var(var)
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
