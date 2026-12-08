//! Text pieces: an error's text, and each captured piece of a concatenation.
use super::super::kinds::Val;
use super::super::lower::{Edge, Key};
use super::{Emitter, Held};
use quench_layers::engine::closed_code::{self as code, ir};
use quench_runtime::staged::sealed;

/// The words of an error record, in order: its class word, its message's bytes and their length (`unwind::ERROR_WORDS`).
const ERROR_CLASS_WORD: usize = 0;
const ERROR_MESSAGE_WORD: usize = 1;
const ERROR_LENGTH_WORD: usize = 2;
/// The separator between an error's class name and its message (`Error.prototype.toString`).
const NAME_SEPARATOR: &[u8] = b": ";

impl<'a, 'f> Emitter<'a, 'f> {
    /// `Error.prototype.toString` of the error record `error` (`unwind::ERROR_WORDS`): its class's name, then `": "`
    /// and its message where it has one, built by the text rows into arena bytes.
    pub(in crate::aot::residual) fn error_text(&mut self, error: ir::Value) -> Held {
        let pointer = self.module.pointer;
        let word = |at| sealed::Place::word(at, sealed::Held::Word);
        let [class, message, length] = [ERROR_CLASS_WORD, ERROR_MESSAGE_WORD, ERROR_LENGTH_WORD]
            .map(|at| quench_layers::engine::closed::field_read(self.b, error, word(at)));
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
        let separator = self.data.address(self.b, NAME_SEPARATOR.to_vec(), pointer);
        let none = code::constant(self.b, pointer, 0);
        let two = code::constant(self.b, pointer, NAME_SEPARATOR.len() as i64);
        let separator_length = code::nonzero_or(self.b, length, two, none);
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
                let (bytes, length) = code::string_text(self.b, string);
                Held::Bytes(bytes, length)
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
