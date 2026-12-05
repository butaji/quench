//! The growing arrays a residual function holds (`facts.grown`): their headers, pushes and pops, and
//! the join of an array of strings into one string value.
use super::*;

impl Emitter<'_, '_> {
    /// The length word of the growing array in frame slot `slot`, from its header.
    pub(in crate::aot::residual) fn grown_length(&mut self, slot: usize) -> ir::Value {
        super::super::register_emit::grown_length_of(self.b, &mut self.vars, slot)
    }

    /// The values pointer of the growing array in frame slot `slot`, from its header.
    pub(in crate::aot::residual) fn grown_values(&mut self, slot: usize) -> ir::Value {
        super::super::register_emit::grown_values_of(self.b, &mut self.vars, slot)
    }

    /// A push of the window's one value onto the growing array in `receiver`: the value as a word of the kind its
    /// values are held in, appended by the push edge, which answers the new length.
    pub(super) fn push(
        &mut self,
        state: &[Val],
        site: (u32, u32),
        receiver: u16,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let values = self
            .module
            .analysis
            .facts
            .grown(site)
            .cloned()
            .ok_or("a push of an array no push grows")?;
        let array = match self.read(usize::from(receiver), &kinds::register(state, receiver)?) {
            Held::Pointer(array) => array,
            _ => return Err("a push to no array".into()),
        };
        let kind = kinds::register(state, window.base)?;
        let held = self.read(usize::from(window.base), &kind);
        let (edge, word) = self.pushed_word(held, &kind, &values)?;
        Ok(Held::Number(
            self.pushed(array, edge, word),
            kinds::RANK_INT32,
        ))
    }

    /// Appends `word` to the growing array `array` and answers its new length: in place where its values have room
    /// (its length below their capacity, `heap::GROWN_CAPACITY`), else by the push edge `edge`, which moves them to
    /// twice the room first (`arena::quench_array_push`). Either path leaves the arrays' headers reloaded.
    fn pushed(&mut self, array: ir::Value, edge: Edge, word: ir::Value) -> ir::Value {
        let int32 = |at| sealed::Place::word(at, sealed::Held::Int32);
        let length = closed::field_read(self.b, array, int32(super::super::heap::GROWN_LENGTH));
        let capacity = closed::field_read(self.b, array, int32(super::super::heap::GROWN_CAPACITY));
        let (room, full, done) = (
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
        );
        let grown = self.b.append_block_param(done, types::I32);
        code::branch_below(self.b, length, capacity, room, full);
        self.b.switch_to_block(room);
        let values_place =
            sealed::Place::word(super::super::heap::GROWN_VALUES, sealed::Held::Word);
        let values = closed::field_read(self.b, array, values_place);
        let held = match edge {
            Edge::ArrayPushNumber => sealed::Held::Float64,
            _ => sealed::Held::Word,
        };
        let address = closed::element(self.b, values, length);
        closed::element_write(self.b, address, sealed::Place::word(0, held), word);
        let longer = code::incremented(self.b, length);
        closed::field_write(
            self.b,
            array,
            int32(super::super::heap::GROWN_LENGTH),
            longer,
        );
        self.reload_headers();
        code::jump(self.b, done, &[longer]);
        self.b.switch_to_block(full);
        let pushed = self.edge_call(edge, &[array, word])[0];
        code::jump(self.b, done, &[pushed]);
        self.b.switch_to_block(done);
        grown
    }

    /// The word of a pushed value of kind `kind`, held as `held`, that an array of `values` takes, and the push edge
    /// that takes it: an int32 sign-extended, an int32-or-absent its word, an address as it is, a string its string
    /// value (`print::string`); a binary64 by the edge that takes one.
    fn pushed_word(
        &mut self,
        held: Held,
        kind: &Val,
        values: &Val,
    ) -> Result<(Edge, ir::Value), String> {
        Ok(match (held, values.held_rank()) {
            (Held::Number(value, from), Some(RANK_INT32)) if from == RANK_INT32 => {
                (Edge::ArrayPush, code::sign_extended(self.b, value))
            }
            (Held::Number(value, from), Some(rank @ kinds::RANK_OPTIONAL)) => {
                (Edge::ArrayPush, self.widen(value, from, rank))
            }
            (Held::Number(value, from), Some(rank)) => {
                (Edge::ArrayPushNumber, self.widen(value, from, rank))
            }
            (held, None) if *values == Val::Str => (
                Edge::ArrayPush,
                super::super::print::string(self, held, kind)?,
            ),
            (Held::Pointer(value), None) if values.is_pointer() => (Edge::ArrayPush, value),
            _ => return Err(format!("a push of {kind:?} to values of {values:?}")),
        })
    }

    /// `array.pop()` of a growing array of pointers (`ops::call`): the pop edge removes its last word and answers it, or
    /// the word the result's kind holds `undefined` as where the array is empty.
    pub(super) fn pop(
        &mut self,
        pc: usize,
        state: &[Val],
        site: (u32, u32),
        receiver: u16,
        result: u16,
    ) -> Result<Held, String> {
        let array = match self.read(usize::from(receiver), &kinds::register(state, receiver)?) {
            Held::Pointer(array) => array,
            _ => return Err("a pop of no array".into()),
        };
        if self.module.analysis.facts.grown(site).is_none() {
            return Err("a pop of an array no push grows".into());
        }
        let absent = match self.after(pc)?.get(usize::from(result)) {
            Some(Val::Union(_, true)) => super::super::register_emit::UNDEFINED_WORD,
            Some(kind) if kind.is_pointer() => 0,
            kind => return Err(format!("a pop answering {kind:?}")),
        };
        let absent = code::constant(self.b, types::I64, absent as i64);
        let word = self.edge_call(Edge::ArrayPop, &[array, absent])[0];
        Ok(Held::Pointer(word))
    }

    /// `array.join(separator)` of a growing array of strings (`ops::call`): each string value's bytes, the
    /// separator's before every one past the first, written by the text rows into one string value (`Val::Str`).
    pub(super) fn join(
        &mut self,
        state: &[Val],
        site: (u32, u32),
        receiver: u16,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let separator = match window.count {
            0 => ",".to_string(),
            _ => match kinds::register(state, window.base)? {
                Val::Text(text) => text.to_string(),
                other => return Err(format!("a join with {other:?}")),
            },
        };
        if self.module.analysis.facts.grown(site) != Some(&Val::Str) {
            return Err("a join of an array of no strings".into());
        }
        let Held::Pointer(array) =
            self.read(usize::from(receiver), &kinds::register(state, receiver)?)
        else {
            return Err("a join of no array".into());
        };
        Ok(self.join_elements(array, &separator))
    }

    /// The text of the values of the growing array `array`, joined by `separator`: a loop over the values, each one's
    /// bytes after the separator's bytes where it is not the first.
    fn join_elements(&mut self, array: ir::Value, separator: &str) -> Held {
        let pointer = self.module.pointer;
        let word = |at| sealed::Place::word(at, sealed::Held::Word);
        let length = closed::field_read(
            self.b,
            array,
            sealed::Place::word(super::super::heap::GROWN_LENGTH, sealed::Held::Int32),
        );
        let values = closed::field_read(self.b, array, word(super::super::heap::GROWN_VALUES));
        let separator_bytes = self
            .data
            .address(self.b, separator.as_bytes().to_vec(), pointer);
        let separator_length = code::constant(self.b, pointer, separator.len() as i64);
        let none = code::constant(self.b, pointer, 0);
        self.edge_call(Edge::TextBegin, &[]);
        let (head, body, done) = (
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
        );
        let index = self.b.append_block_param(head, types::I32);
        let zero = code::constant(self.b, types::I32, 0);
        code::jump(self.b, head, &[zero]);
        self.b.switch_to_block(head);
        code::branch_below(self.b, index, length, body, done);
        self.b.switch_to_block(body);
        let between = code::nonzero_or(self.b, index, separator_length, none);
        self.edge_call(Edge::TextBytes, &[separator_bytes, between]);
        let at = closed::element(self.b, values, index);
        let string = closed::element_read(self.b, at, word(0));
        let count = closed::field_read(self.b, string, word(0));
        let bytes = code::string_bytes(self.b, string);
        self.edge_call(Edge::TextBytes, &[bytes, count]);
        let next = code::incremented(self.b, index);
        code::jump(self.b, head, &[next]);
        self.b.switch_to_block(done);
        Held::Pointer(self.edge_call(Edge::TextString, &[])[0])
    }
}
