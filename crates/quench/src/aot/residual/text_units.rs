//! `charCodeAt` of a Static text at an index the build does not hold (`ops::text_unit`): a read of the text's wide
//! units, laid out once as read-only data, at the index's int32; `charAt` of an ASCII one, the string value of one
//! unit off a table of such strings, one record each; `substr` of an edge row's ASCII string, the bytes past a start.
//! A run-time string's `length` and `charCodeAt` read its bytes where it is ASCII, else its row past ASCII
//! (`string_slice_edges`); `charAt` of a unit past ASCII restarts the run as the engine's (`fallback`).
use super::emit::{Emitter, Held};
use super::kinds::{self, RANK_INT32, RANK_NUMBER, RANK_OPTIONAL, Val};
use super::lower::Edge;
use quench_layers::engine::closed;
use quench_layers::engine::closed_code::{self as code, STRING_LENGTH_BYTES, ir};
use quench_runtime::bytecode::RegisterWindow;
use quench_runtime::staged::code_units::WIDE_UNIT_BYTES;

/// A one-unit string's record: its length word, then a word holding its one byte, as a shift.
const CHAR_RECORD_SHIFT: i64 = 4;
/// The last ASCII unit.
pub(super) const ASCII_MAX: u8 = 0x7f;

/// Appends the record of the one-unit string of the ASCII `unit` to `table`.
fn push_char_record(table: &mut Vec<u8>, unit: u8) {
    let start = table.len();
    table.extend_from_slice(&1u64.to_le_bytes());
    table.push(unit);
    table.resize(start + (1 << CHAR_RECORD_SHIFT), 0);
}

impl Emitter<'_, '_> {
    /// The unit of the text in `receiver` at the int32 in the window's first register, of the result kind `kind`: an
    /// int32 where the index lies within the text, else a Number (NaN past either end).
    pub(super) fn text_unit(
        &mut self,
        state: &[Val],
        receiver: u16,
        window: RegisterWindow,
        kind: Option<&Val>,
    ) -> Result<Held, String> {
        let (Val::Text(text), true) = (kinds::register(state, receiver)?, window.count > 0) else {
            return Err(format!("a charCodeAt of {kind:?}"));
        };
        let units: Vec<u16> = text.get().encode_utf16().collect();
        let bytes = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();
        let address = self
            .data
            .aligned(self.b, bytes, WIDE_UNIT_BYTES, ir::types::I64);
        let index_kind = kinds::register(state, window.base)?;
        let Held::Number(index, RANK_INT32) = self.read(usize::from(window.base), &index_kind)
        else {
            return Err(format!("a charCodeAt at {index_kind:?}"));
        };
        Ok(match kind {
            Some(Val::Int(_)) => {
                Held::Number(closed::wide_unit(self.b, address, index), RANK_INT32)
            }
            Some(Val::Number) => Held::Number(
                closed::unit_or_nan(self.b, address, index, units.len() as i64),
                RANK_NUMBER,
            ),
            kind => return Err(format!("a charCodeAt of {kind:?}")),
        })
    }

    /// The one-unit string of the ASCII text in `receiver` at the int32 in the window's first register: its record in
    /// a table of the text's units, the empty string's past either end.
    pub(super) fn text_char(
        &mut self,
        state: &[Val],
        receiver: u16,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let (Val::Text(text), true) = (kinds::register(state, receiver)?, window.count > 0) else {
            return Err("a charAt of no text".into());
        };
        let mut table = Vec::with_capacity(text.get().len() << CHAR_RECORD_SHIFT);
        for unit in text.get().bytes() {
            push_char_record(&mut table, unit);
        }
        let records = self.data.words(self.b, table, ir::types::I64);
        let empty = self.data.words(
            self.b,
            vec![0; STRING_LENGTH_BYTES as usize],
            ir::types::I64,
        );
        let index_kind = kinds::register(state, window.base)?;
        let Held::Number(index, RANK_INT32) = self.read(usize::from(window.base), &index_kind)
        else {
            return Err(format!("a charAt at {index_kind:?}"));
        };
        let layout = (text.get().len() as i64, CHAR_RECORD_SHIFT);
        Ok(Held::Pointer(closed::record_or(
            self.b, records, index, layout, empty,
        )))
    }

    /// `length` of the run-time string in `slot`, of kind `kind`, where it is present (else a restart): an ASCII
    /// string's byte count, else its row's count of units (`Edge::StringUnits`).
    pub(super) fn string_length(&mut self, slot: usize, kind: &Val) -> Result<ir::Value, String> {
        let Held::Pointer(string) = self.read(slot, kind) else {
            return Err("a length of no string value".into());
        };
        if *kind == Val::NullishStr {
            let present = code::string_present(self.b, string);
            self.restart_unless(|b, held, restart| code::branch(b, present, held, restart));
        }
        let word = code::string_word(self.b, string);
        let ascii = code::string_ascii(self.b, word);
        let count = |emitter: &mut Self| code::count(emitter.b, word);
        Ok(self.inline_or_edge(ascii, count, (Edge::StringUnits, &[string])))
    }

    /// `charCodeAt` of the run-time string in `receiver` at the int32 in the window's first register.
    pub(super) fn string_unit(
        &mut self,
        state: &[Val],
        receiver: u16,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let unit = self.ascii_unit(state, receiver, window)?;
        Ok(Held::Number(unit, RANK_INT32))
    }

    /// `charAt` of the run-time string in `receiver` at the int32 in the window's first register: the record of its
    /// unit in a table of every ASCII unit's one-unit string.
    pub(super) fn string_char(
        &mut self,
        state: &[Val],
        receiver: u16,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let unit = self.ascii_unit(state, receiver, window)?;
        self.restart_unless_ascii(unit, ir::types::I32);
        Ok(Held::Pointer(self.ascii_string(unit)))
    }

    /// Goes on where the unit `word`, of `lane`, is ASCII, else restarts the run: the one-unit strings' table holds
    /// those alone (`ascii_string`).
    fn restart_unless_ascii(&mut self, word: ir::Value, lane: ir::Type) {
        let units = code::constant(self.b, lane, i64::from(ASCII_MAX) + 1);
        let ascii = code::in_bounds(self.b, word, units);
        self.restart_unless(|b, held, restart| code::branch(b, ascii, held, restart));
    }

    /// `String.fromCharCode` of the number (narrowed to int32, else a restart) or int32-or-absent word in the window's first register: its one-unit string
    /// where it is ASCII, else a restart. An absent word, sign-extended below every int32, is no ASCII unit either.
    pub(super) fn unit_string(
        &mut self,
        state: &[Val],
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let kind = kinds::register(state, window.base)?;
        if window.count != 1 {
            return Err(format!("a fromCharCode of {} units", window.count));
        }
        let (word, lane) = match kind {
            Val::Optional(..) => match self.read(usize::from(window.base), &kind) {
                Held::Number(word, RANK_OPTIONAL) => (word, ir::types::I64),
                _ => return Err(format!("a fromCharCode of {kind:?}")),
            },
            _ => (self.int32_register(state, window.base)?, ir::types::I32),
        };
        if !ascii_unit_kind(&kind) {
            self.restart_unless_ascii(word, lane);
        }
        let unit = match lane == ir::types::I64 {
            true => code::count(self.b, word),
            false => word,
        };
        Ok(Held::Pointer(self.ascii_string(unit)))
    }

    /// The one-unit string of the ASCII int32 `unit`: its record in a table of every ASCII unit's.
    fn ascii_string(&mut self, unit: ir::Value) -> ir::Value {
        let mut table = Vec::with_capacity((usize::from(ASCII_MAX) + 1) << CHAR_RECORD_SHIFT);
        for unit in 0..=ASCII_MAX {
            push_char_record(&mut table, unit);
        }
        let records = self.data.words(self.b, table, ir::types::I64);
        let layout = (i64::from(ASCII_MAX) + 1, CHAR_RECORD_SHIFT);
        closed::record_or(self.b, records, unit, layout, records)
    }

    /// The unit of the run-time string in `receiver` at the int32 in the window's first register: read inline where
    /// the string is ASCII and the index lies within it, else by the string's row (`Edge::StringUnit`); an index past
    /// its units restarts the run.
    fn ascii_unit(
        &mut self,
        state: &[Val],
        receiver: u16,
        window: RegisterWindow,
    ) -> Result<ir::Value, String> {
        let (Held::Pointer(string), true) = (
            self.read(usize::from(receiver), &Val::Str),
            window.count > 0,
        ) else {
            return Err("a unit of no string value".into());
        };
        let index = self.int32_register(state, window.base)?;
        let word = code::string_word(self.b, string);
        let within = code::ascii_unit_within(self.b, word, index);
        let read = |emitter: &mut Self| code::ascii_unit(emitter.b, string, index);
        let unit = self.inline_or_edge(within, read, (Edge::StringUnit, &[string, index]));
        let units = code::constant(self.b, ir::types::I32, i64::from(u16::MAX) + 1);
        let found = code::in_bounds(self.b, unit, units);
        self.restart_unless(|b, held, restart| code::branch(b, found, held, restart));
        Ok(unit)
    }

    /// `substr(start)` of the edge row's ASCII string in `receiver` from the Static start in the window's first
    /// register: its bytes past the start, none where the start lies past them.
    pub(super) fn bytes_suffix(
        &mut self,
        state: &[Val],
        receiver: u16,
        window: RegisterWindow,
    ) -> Result<Held, String> {
        let (Held::Bytes(bytes, length), Val::Int(start)) = (
            self.read(usize::from(receiver), &Val::Bytes),
            kinds::register(state, window.base)?,
        ) else {
            return Err("a substr of no string".into());
        };
        let (bytes, length) = closed::suffix(self.b, (bytes, length), start.min);
        Ok(Held::Bytes(bytes, length))
    }
}

/// Whether `kind` is an int32 whose range proves it an ASCII unit, a fact `String.fromCharCode` needs no check of.
pub(super) fn ascii_unit_kind(kind: &Val) -> bool {
    kind.rank() == Some(super::kinds::RANK_INT32)
        && kind
            .range()
            .is_some_and(|range| range.min >= 0 && range.max <= i64::from(ASCII_MAX))
}
