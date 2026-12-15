//! Atomics builtins: atomic validation.

use super::*;
use crate::heap::BufferState;

impl Vm {
    pub(super) fn atomic_array_kind(
        &mut self,
        p: &ResidualProgram,
        view: Value,
    ) -> Result<TypedArrayKind, JsError> {
        let Some(kind) = self.typed_array_kind(view) else {
            return Err(self.type_error(p, "Atomics requires an integer typed array".into()));
        };
        if !matches!(
            kind,
            TypedArrayKind::Int8
                | TypedArrayKind::Uint8
                | TypedArrayKind::Int16
                | TypedArrayKind::Uint16
                | TypedArrayKind::Int32
                | TypedArrayKind::Uint32
                | TypedArrayKind::BigInt64
                | TypedArrayKind::BigUint64
        ) || self.typed_array_out_of_bounds(view)
        {
            return Err(
                self.type_error(p, "Atomics requires an attached integer typed array".into())
            );
        }
        Ok(kind)
    }

    pub(super) fn atomic_index(
        &mut self,
        p: &ResidualProgram,
        value: Option<Value>,
    ) -> Result<usize, JsError> {
        let number = self.to_number(p, value.unwrap_or(Value::UNDEFINED))?;
        crate::units::to_index(number)
            .ok_or_else(|| self.range_error(p, "Atomics index is out of range".into()))
    }

    pub(super) fn atomic_validate_index(
        &mut self,
        p: &ResidualProgram,
        length: usize,
        index: usize,
    ) -> Result<(), JsError> {
        if index >= length {
            return Err(self.range_error(p, "Atomics index is out of range".into()));
        }
        Ok(())
    }

    pub(super) fn atomic_require_writable(
        &mut self,
        p: &ResidualProgram,
        view: Value,
    ) -> Result<(), JsError> {
        if let Some(Cell::TypedArray { buffer, .. }) = self.heap.get(view)
            && matches!(
                self.heap.get(*buffer),
                Some(Cell::ArrayBuffer {
                    state: BufferState::Immutable,
                    ..
                })
            )
        {
            return Err(self.type_error(p, "Atomics operation requires a writable buffer".into()));
        }
        Ok(())
    }

    pub(super) fn typed_array_buffer(&self, view: Value) -> Option<Value> {
        match self.heap.get(view) {
            Some(Cell::TypedArray { buffer, .. }) => Some(*buffer),
            _ => None,
        }
    }
}
