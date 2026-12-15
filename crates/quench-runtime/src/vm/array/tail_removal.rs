//! Array builtins: tail removal.

use super::*;

impl Vm {
    /// `pop` of a dense array as one removal, when its last element is present: the generic
    /// steps read that own data element, delete it and shorten `length` by one. An empty
    /// array answers `undefined`; a hole, which its prototypes answer, takes the general path
    /// (`None`), as does any other receiver. The one core of `Array.prototype.pop`, called by
    /// the general native and the steady call path alike.
    #[inline(always)]
    pub fn array_pop_dense(&mut self, this: Value) -> Option<Value> {
        if !self.heap.holds_ordinary_elements(this) {
            return self.array_pop_slow(this);
        }
        self.array_pop_proved(this)
    }

    /// `array_pop_dense` of a receiver whose ordinary-elements proof the call row holds
    /// (`native_calls::quicken_ordinary_native`): no element check. The receiver kind stays per-value.
    #[inline(always)]
    pub fn array_pop_proved(&mut self, this: Value) -> Option<Value> {
        let object = self.heap.record_array(this)?;
        let records = self.heap.array_record_base()?;
        // A shorter array falsifies the proofs a prototype's elements and the running lane's
        // storage proofs hold, so they retire before the removal.
        object.announce_shrinking(self.heap.extras_arena());
        match crate::staged::builtins::concrete_array_pop(&self.heap, records, this) {
            Some(popped) => Some(popped),
            None => self.array_pop_slow(this),
        }
    }

    /// `array_pop_dense` past the staged removal, which declines a shared backing, a non-ordinary
    /// one and a hole: an empty array answers `undefined`, a hole (which its prototypes answer)
    /// takes the general path (`None`), and otherwise the backing is made unique first (its
    /// copy-on-write) and the last element leaves it.
    #[inline(never)]
    pub(super) fn array_pop_slow(&mut self, this: Value) -> Option<Value> {
        let length = self.dense_array_length(this)?;
        let Some(last) = length.checked_sub(1) else {
            return Some(Value::UNDEFINED);
        };
        if self
            .heap
            .array(this)?
            .element_at(last, self.heap.extras_arena(), self.heap.element_arena())
            .is_some_and(Value::is_deleted)
        {
            return None;
        }
        // Removing stores no reference, which the write barrier passes.
        self.heap.array_store_mut(this, Value::UNDEFINED)?;
        let (elements, arena) = self.heap.array_elements_and_arena(this)?;
        super::super::index::mutable_array_elements(elements, arena).pop(arena)
    }

    pub(in crate::vm) fn array_pop_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        if let Some(value) = self.array_pop_dense(this) {
            return Ok(value);
        }
        self.array_pop_with_array_like_semantics(p, this)
    }

    pub(super) fn array_pop_with_array_like_semantics(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<Value, JsError> {
        let object = self.box_object_or_type_error(p, this)?;
        let length = self.array_like_length(p, object)?;
        if length == 0 {
            self.set_array_like_length(p, object, 0)?;
            return Ok(Value::UNDEFINED);
        }
        let last = length - 1;
        let value = self.get_index(p, object, Value::number(last as f64))?;
        let deleted = self.object_delete_property(p, &[object, Value::number(last as f64)])?;
        if !self.truthy(deleted) {
            return Err(self.type_error(p, "cannot delete array-like element".into()));
        }
        self.set_array_like_length(p, object, last)?;
        Ok(value)
    }
}
