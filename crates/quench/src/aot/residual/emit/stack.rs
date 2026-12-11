//! Growing arrays: push, pop and join of the arrays a literal grows.
use super::super::kinds;
use super::super::kinds::{Val, RANK_INT32};
use super::super::lower::Edge;
use super::{Emitter, Held};
use quench_layers::engine::closed;
use quench_layers::engine::closed_code::ir::types;
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::bytecode::RegisterWindow;
use quench_runtime::staged::sealed;

impl<'a, 'f> Emitter<'a, 'f> {
    /// A push of the value in `value` onto the growing array of literal `site` in `receiver`: the value as a word of
    /// the kind its values are held in, appended by the push edge, which answers the new length.
    pub(in crate::aot::residual) fn push_register(
        &mut self,
        state: &[Val],
        site: (u32, u32),
        receiver: u16,
        value: u16,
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
        let kind = kinds::register(state, value)?;
        let held = self.read(usize::from(value), &kind);
        let (edge, word) = self.pushed_word(held, &kind, &values)?;
        Ok(Held::Number(
            self.pushed(array, edge, word),
            kinds::RANK_INT32,
        ))
    }

    /// Appends `word` to the growing array `array` and answers its new length: in place where its values have room
    /// (its length below their capacity, `heap::GROWN_CAPACITY`), else by the push edge `edge`, which moves them to
    /// twice the room first (`arena::quench_array_push`). Either path leaves the arrays' headers reloaded.
    pub(super) fn pushed(&mut self, array: ir::Value, edge: Edge, word: ir::Value) -> ir::Value {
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
    /// value (`print::string`), a value in an array of dynamic words its word (`Emitter::boxed`); a binary64 by the edge
    /// that takes one.
    pub(super) fn pushed_word(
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
            (held, _) if matches!(values, Val::Dynamic(..)) => {
                (Edge::ArrayPush, self.boxed(held, kind)?)
            }
            (Held::Pointer(value), None) if values.is_pointer() => (Edge::ArrayPush, value),
            _ => return Err(format!("a push of {kind:?} to values of {values:?}")),
        })
    }

    /// `array.pop()` of a growing array of pointers (`ops::call`), in place: its last word, cleared in its values (a popped
    /// value stays alive only while the caller holds it), or the word the result's kind holds `undefined` as where the
    /// array is empty.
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
        // An int32 array's words are sign-extended int32s, so its last word, else `undefined`'s, is the
        // int32-or-absent word (`Val::Optional`).
        let (absent, optional) = match self.after(pc)?.get(usize::from(result)) {
            Some(Val::Optional(..)) => (code::ABSENT_INT32, true),
            Some(Val::Union(_, true)) => (super::super::register_emit::UNDEFINED_WORD as i64, false),
            Some(kind) if kind.is_pointer() => (0, false),
            kind => return Err(format!("a pop answering {kind:?}")),
        };
        let absent = code::constant(self.b, types::I64, absent);
        let word = self.popped(array, absent);
        Ok(match optional {
            true => Held::Number(word, kinds::RANK_OPTIONAL),
            false => Held::Pointer(word),
        })
    }

    /// Removes the last word of the growing array `array` and answers it, else `absent` where it is empty; the arrays'
    /// headers are reloaded after.
    pub(super) fn popped(&mut self, array: ir::Value, absent: ir::Value) -> ir::Value {
        let length_place =
            sealed::Place::word(super::super::heap::GROWN_LENGTH, sealed::Held::Int32);
        let length = closed::field_read(self.b, array, length_place);
        let (held, empty, done) = (
            self.b.create_block(),
            self.b.create_block(),
            self.b.create_block(),
        );
        let word = self.b.append_block_param(done, types::I64);
        code::branch(self.b, length, held, empty);
        self.b.switch_to_block(empty);
        code::jump(self.b, done, &[absent]);
        self.b.switch_to_block(held);
        let shorter = code::offset(self.b, length, -1);
        closed::field_write(self.b, array, length_place, shorter);
        let values = closed::field_read(
            self.b,
            array,
            sealed::Place::word(super::super::heap::GROWN_VALUES, sealed::Held::Word),
        );
        let address = closed::element(self.b, values, shorter);
        let slot = sealed::Place::word(0, sealed::Held::Word);
        let last = closed::element_read(self.b, address, slot);
        let cleared = code::constant(self.b, types::I64, 0);
        closed::element_write(self.b, address, slot, cleared);
        self.reload_headers();
        code::jump(self.b, done, &[last]);
        self.b.switch_to_block(done);
        word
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
        let pointer = self.module.pointer;
        let separator = self.join_separator(state, window)?;
        if self.module.analysis.facts.grown(site) != Some(&Val::Str) {
            return Err("a join of an array of no strings".into());
        }
        let Held::Pointer(array) =
            self.read(usize::from(receiver), &kinds::register(state, receiver)?)
        else {
            return Err("a join of no array".into());
        };
        let length = closed::field_read(
            self.b,
            array,
            sealed::Place::word(super::super::heap::GROWN_LENGTH, sealed::Held::Int32),
        );
        let values = closed::field_read(
            self.b,
            array,
            sealed::Place::word(super::super::heap::GROWN_VALUES, sealed::Held::Word),
        );
        let separator_bytes = self
            .data
            .address(self.b, separator.as_bytes().to_vec(), pointer);
        let separator_length = code::constant(self.b, pointer, separator.len() as i64);
        let none = code::constant(self.b, pointer, 0);
        self.edge_call(Edge::TextBegin, &[]);
        self.join_pieces(values, length, [separator_bytes, separator_length], none);
        Ok(Held::Pointer(self.edge_call(Edge::TextString, &[])[0]))
    }

    /// The separator `join` writes between the strings: its text argument, or `,` where there is none.
    fn join_separator(&self, state: &[Val], window: RegisterWindow) -> Result<String, String> {
        match window.count {
            0 => Ok(",".to_string()),
            _ => match kinds::register(state, window.base)? {
                Val::Text(text) => Ok(text.to_string()),
                other => Err(format!("a join with {other:?}")),
            },
        }
    }

    /// The text of each of the `length` strings of `values`, with the separator's bytes (`separator`: address, length)
    /// before every one past the first, written in a loop over the indices.
    fn join_pieces(
        &mut self,
        values: ir::Value,
        length: ir::Value,
        separator: [ir::Value; 2],
        none: ir::Value,
    ) {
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
        let between = code::nonzero_or(self.b, index, separator[1], none);
        self.edge_call(Edge::TextBytes, &[separator[0], between]);
        let at = closed::element(self.b, values, index);
        let string = closed::element_read(self.b, at, sealed::Place::word(0, sealed::Held::Word));
        let (bytes, count) = code::string_text(self.b, string);
        self.edge_call(Edge::TextBytes, &[bytes, count]);
        let next = code::incremented(self.b, index);
        code::jump(self.b, head, &[next]);
        self.b.switch_to_block(done);
    }
}
