use super::*;
use crate::staged::Sloppy;

mod array_literals;
mod dense_storage;
mod element;
mod element_reads;
mod element_writes;
mod keys;

impl Vm {
    pub fn get_index(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: Value,
    ) -> Result<Value, JsError> {
        if p.key_rule == crate::bytecode::KeyRule::TypedValue {
            if let Some(value) = self.dense_array_element(object, key) {
                return Ok(value);
            }
            return self.get_index_slow(p, object, key);
        }
        if let Some(index) = self.array_index_key_for(key, p.key_rule)
            && let Some(read) = self.indexed_element_get(p, object, key, index as usize)
        {
            return read;
        }
        // A symbol or an existing non-index name that the plain chain walk answers, as the
        // lane reads it (`plain_keyed_get`): no guest code runs before the slow path would.
        if let Some(value) = self.plain_keyed_get(object, key) {
            return Ok(value);
        }
        self.get_index_slow(p, object, key)
    }

    #[inline(never)]
    pub(super) fn set_index(
        &mut self,
        p: &ResidualProgram,
        object: Value,
        key: Value,
        value: Value,
    ) -> Result<(), JsError> {
        self.set_index_mode::<Sloppy>(p, object, key, value)
    }
}

#[cfg(test)]
#[path = "index/tests.rs"]
mod tests;
