//! Sequence length (`MetaHook::Len`) and O(1)/O(log n) 1-based border discovery.

use super::super::*;
use super::MetaHook;
use crate::heap::NormalizedKey;

impl Vm {
    /// Evaluates sequence length (`MetaHook::Len` first on tables, else structural border).
    pub(in crate::vm) fn sequence_border(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<Value, JsError> {
        if let Some(length) = self.string_length(value) {
            return Ok(self.exact_int64(length as i64));
        }
        if self.meta_hook_reachable(MetaHook::Len, value)
            && let Some(method) = self.raw_meta_hook(value, MetaHook::Len)
        {
            return self.call_value(p, method, Value::UNDEFINED, &[value, value]);
        }
        if self.object_data(value).is_none() {
            return Err(self.expected_error(p, Expected::AttemptToGetLengthOfValue));
        }
        let border = self.table_border(value);
        Ok(self.exact_int64(border))
    }

    /// Computes raw structural sequence border without metadata hook dispatch.
    pub(crate) fn raw_sequence_border(&self, value: Value) -> i64 {
        self.string_length(value)
            .map_or_else(|| self.table_border(value), |length| length as i64)
    }

    fn table_border(&self, value: Value) -> i64 {
        let Some(object) = self.heap.object(value) else {
            return self.binary_search_border(value, 0);
        };
        let is_array = object.is_array();
        let dense_len = object.element_len_where(
            is_array,
            &self.heap.extras_arena,
            &self.heap.element_arena,
        );
        if !object.is_one_based_array(&self.heap.extras_arena, &self.heap.element_arena) {
            if is_array {
                return dense_len as i64;
            }
            return if !self.heap.object_has_value_keys(value) {
                0
            } else {
                self.binary_search_border(value, 0)
            };
        }
        if dense_len == 0 {
            let has_keys = self.heap.object_has_value_keys(value);
            return if !has_keys { 0 } else { self.binary_search_border(value, 0) };
        }
        if object
            .element_at_where(
                is_array,
                dense_len - 1,
                &self.heap.extras_arena,
                &self.heap.element_arena,
            )
            .is_some_and(|v| !v.is_deleted())
            && self
                .heap
                .object_value_key_get(value, NormalizedKey::Int((dense_len + 1) as i64))
                .is_none()
        {
            return dense_len as i64;
        }
        self.binary_search_border(value, dense_len)
    }

    fn binary_search_border(&self, object: Value, dense_len: usize) -> i64 {
        const MIN_PROBE_HIGH: usize = 2;
        const BISECT_FACTOR: usize = 2;
        if !self.positive_int_present(object, 1) {
            return 0;
        }
        let mut lo: usize = 1;
        let mut hi: usize = dense_len.max(MIN_PROBE_HIGH);
        while self.positive_int_present(object, hi) {
            lo = hi;
            hi = match hi.checked_mul(BISECT_FACTOR) {
                Some(next) => next,
                None => return hi as i64,
            };
        }
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / BISECT_FACTOR;
            if self.positive_int_present(object, mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        lo as i64
    }

    #[inline]
    fn positive_int_present(&self, object: Value, index: usize) -> bool {
        if index == 0 {
            return false;
        }
        let Some(data) = self.heap.object(object) else {
            return false;
        };
        let is_array = data.is_array();
        if data.is_one_based_array(&self.heap.extras_arena, &self.heap.element_arena) {
            let slot = index - 1;
            if slot < data.element_len_where(is_array, &self.heap.extras_arena, &self.heap.element_arena)
            {
                if data
                    .element_at_where(is_array, slot, &self.heap.extras_arena, &self.heap.element_arena)
                    .is_some_and(|v| !v.is_deleted())
                {
                    return true;
                }
                if !self.heap.object_has_value_keys(object) {
                    return false;
                }
            }
        }
        self.heap
            .object_value_key_get(object, NormalizedKey::Int(index as i64))
            .is_some()
    }
}
