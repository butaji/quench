//! `charCodeAt` of a Static text at an index the build does not hold (`ops::text_unit`): a read of the text's wide
//! units, laid out once as read-only data, at the index's int32; `charAt` of an ASCII one, the string value of one
//! unit off a table of such strings, one record each; `substr` of an edge row's ASCII string, the bytes past a start.
use super::emit::{Emitter, Held};
use super::kinds::{self, Val, RANK_INT32, RANK_NUMBER};
use quench_layers::engine::closed;
use quench_layers::engine::closed_code::{ir, STRING_LENGTH_BYTES};
use quench_runtime::bytecode::RegisterWindow;
use quench_runtime::staged::code_units::WIDE_UNIT_BYTES;

/// A one-unit string's record: its length word, then a word holding its one byte, as a shift.
const CHAR_RECORD_SHIFT: i64 = 4;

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
        let record = 1usize << CHAR_RECORD_SHIFT;
        let mut table = Vec::with_capacity(text.get().len() * record);
        for unit in text.get().bytes() {
            let start = table.len();
            table.extend_from_slice(&1u64.to_le_bytes());
            table.push(unit);
            table.resize(start + record, 0);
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
