//! `charCodeAt` of a Static text at an index the build does not hold (`ops::text_unit`): a read of the text's wide
//! units, laid out once as read-only data, at the index's int32.
use super::emit::{Emitter, Held};
use super::kinds::{self, RANK_INT32, RANK_NUMBER, Val};
use quench_layers::engine::closed;
use quench_layers::engine::closed_code::ir;
use quench_runtime::bytecode::RegisterWindow;
use quench_runtime::staged::code_units::WIDE_UNIT_BYTES;

impl Emitter<'_, '_> {
    /// The unit of the text in `receiver` at the int32 in the window's first register, of the result kind `kind`: an
    /// int32 where the index lies within the text, else a Number (NaN past either end).
    pub(super) fn text_unit(&mut self, state: &[Val], receiver: u16, window: RegisterWindow, kind: Option<&Val>) -> Result<Held, String> {
        let (Val::Text(text), true) = (kinds::register(state, receiver)?, window.count > 0) else {
            return Err(format!("a charCodeAt of {kind:?}"));
        };
        let units: Vec<u16> = text.get().encode_utf16().collect();
        let bytes = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();
        let address = self.data.aligned(self.b, bytes, WIDE_UNIT_BYTES, ir::types::I64);
        let index_kind = kinds::register(state, window.base)?;
        let Held::Number(index, RANK_INT32) = self.read(usize::from(window.base), &index_kind) else {
            return Err(format!("a charCodeAt at {index_kind:?}"));
        };
        Ok(match kind {
            Some(Val::Int(_)) => Held::Number(closed::wide_unit(self.b, address, index), RANK_INT32),
            Some(Val::Number) => Held::Number(closed::unit_or_nan(self.b, address, index, units.len() as i64), RANK_NUMBER),
            kind => return Err(format!("a charCodeAt of {kind:?}")),
        })
    }
}
