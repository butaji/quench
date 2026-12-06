//! Text of one residual function: the parts a string concatenation captures, the error text an error record
//! writes, and the pieces a print or a join copies.
use super::*;

impl Emitter<'_, '_> {
    /// The plan of a `+` whose value is a concatenation the build holds as Static pieces (`Val::Concat`): each
    /// operand's value captured as its piece, and the row's general arm defining the Static value.
    pub(in crate::aot::residual) fn concat_plan(
        &mut self,
        pc: usize,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<ClosedPlans>, String> {
        let Some(result) = instruction.defined_register() else {
            return Ok(None);
        };
        if !matches!(
            self.after(pc)?.get(usize::from(result)),
            Some(Val::Concat(_))
        ) {
            return Ok(None);
        }
        for (side, operand) in [
            (0u8, instruction.operand_b()),
            (1u8, instruction.operand_c()),
        ] {
            let (held, kind) = self.operand(state, operand)?;
            self.capture(pc as u32, side, held, &kind);
        }
        let placeholder = code::constant(self.b, self.module.pointer, 0);
        Ok(Some(ClosedPlans {
            number: Operation::<u64, ()>::number_of(instruction),
            float: true,
            host: Some((placeholder, Rep::Static)),
            ..ClosedPlans::default()
        }))
    }

    /// Whether `instruction` is a string chain's part (ToString of a primitive, `ops::unary`) of a string held as its
    /// bytes, which is its own part: the bytes go to the result here, and no row runs.
    pub(in crate::aot::residual) fn bytes_part(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<bool, String> {
        if !string_part(instruction) {
            return Ok(false);
        }
        let source = instruction.register_b();
        let kind = kinds::register(state, source)?;
        let held = self.read(usize::from(source), &kind);
        if !matches!(held, Held::Bytes(..)) {
            return Ok(false);
        }
        self.write(usize::from(instruction.result_register()), &kind, held);
        Ok(true)
    }

    /// The plan of a string chain's part (ToString of a primitive, `ops::unary`): the part's own value, which its
    /// piece converts where the concatenation is written, as the row's general arm.
    pub(in crate::aot::residual) fn part_plan(
        &mut self,
        state: &[Val],
        instruction: WideInstruction,
    ) -> Result<Option<ClosedPlans>, String> {
        if !string_part(instruction) {
            return Ok(None);
        }
        let source = instruction.register_b();
        let held = self.read(usize::from(source), &kinds::register(state, source)?);
        let host = match register_emit::rep_of(held) {
            (Some(word), rep) => (word, rep),
            (None, rep) => (code::constant(self.b, self.module.pointer, 0), rep),
        };
        Ok(Some(ClosedPlans {
            host: Some(host),
            ..ClosedPlans::default()
        }))
    }

    /// `Error.prototype.toString` of the error record `error` (`unwind::ERROR_WORDS`): its class's name, then `": "`
    /// and its message where it has one, built by the text rows into arena bytes.
    pub(in crate::aot::residual) fn error_text(&mut self, error: ir::Value) -> Held {
        let pointer = self.module.pointer;
        let word = |at| sealed::Place::word(at, sealed::Held::Word);
        let words: [ir::Value; host::unwind::ERROR_WORDS] =
            std::array::from_fn(|at| closed::field_read(self.b, error, word(at)));
        let [class, message, length] = words;
        let names = host::unwind::ERROR_NAMES;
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
        let separator = self.data.address(self.b, ERROR_SEPARATOR.to_vec(), pointer);
        let none = code::constant(self.b, pointer, 0);
        let separator_length = code::constant(self.b, pointer, ERROR_SEPARATOR.len() as i64);
        let separator_length = code::nonzero_or(self.b, length, separator_length, none);
        self.edge_call(Edge::TextBegin, &[]);
        self.edge_call(Edge::TextBytes, &[name, name_length]);
        self.edge_call(Edge::TextBytes, &[separator, separator_length]);
        self.edge_call(Edge::TextBytes, &[message, length]);
        let length_at = self.length_slot();
        let bytes = self.edge_call(Edge::TextEnd, &[length_at])[0];
        Held::Bytes(bytes, code::slot_word(self.b, pointer, length_at))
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

    pub(in crate::aot::residual) fn piece(&mut self, key: Key) -> ir::Value {
        let var = self.vars.get(self.b, key);
        self.b.use_var(var)
    }
}

/// The text between an error's class name and its message (`Error.prototype.toString`).
const ERROR_SEPARATOR: &[u8] = b": ";

/// Whether `instruction` is a string chain's part: ToString of a primitive (`ops::unary`).
fn string_part(instruction: WideInstruction) -> bool {
    instruction.op().immediate_role() == ImmediateRole::UnaryOperator
        && [
            quench_runtime::bytecode::UNARY_ADD_OPERAND_STRING,
            quench_runtime::bytecode::UNARY_TO_STRING_PRIMITIVE,
        ]
        .contains(&instruction.unary_operator())
}
