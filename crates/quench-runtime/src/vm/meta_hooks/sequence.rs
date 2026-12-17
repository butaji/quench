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
        let Some(object) = self.object_data(value) else {
            return Err(self.expected_error(p, Expected::AttemptToGetLengthOfValue));
        };
        let border = self.table_border(object);
        Ok(self.exact_int64(border))
    }

    /// Computes raw structural sequence border without metadata hook dispatch.
    pub(crate) fn raw_sequence_border(&self, value: Value) -> i64 {
        self.string_length(value).map_or_else(
            || {
                self.object_data(value)
                    .map_or(0, |object| self.table_border(object))
            },
            |length| length as i64,
        )
    }

    /// No guest code runs after hook dispatch. Borrow the table once for both
    /// dense and sparse probes, including the entire fallback search.
    fn table_border(&self, object: &Object) -> i64 {
        let extras = &self.heap.extras_arena;
        let arena = &self.heap.element_arena;
        let array = object.is_array();
        let dense_len = if object.is_one_based_array(extras, arena) {
            object.element_len_where(array, extras, arena)
        } else if array {
            return object.element_len_where(array, extras, arena) as i64;
        } else {
            0
        };
        if dense_len == 0 {
            if !object.has_value_keys(extras) {
                return 0;
            }
        } else if object
            .element_at_where(array, dense_len - 1, extras, arena)
            .is_some_and(|v| !v.is_deleted())
            && object
                .value_key_get(extras, NormalizedKey::Int((dense_len + 1) as i64))
                .is_none()
        {
            return dense_len as i64;
        }
        self.binary_search_border(object, dense_len)
    }

    fn binary_search_border(&self, object: &Object, dense_len: usize) -> i64 {
        const MIN_PROBE_HIGH: usize = 2;
        const BISECT_FACTOR: usize = 2;
        if !self.positive_int_present(object, dense_len, 1) {
            return 0;
        }
        let mut lo: usize = 1;
        let mut hi: usize = dense_len.max(MIN_PROBE_HIGH);
        while self.positive_int_present(object, dense_len, hi) {
            lo = hi;
            hi = match hi.checked_mul(BISECT_FACTOR) {
                Some(next) => next,
                None => return hi as i64,
            };
        }
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / BISECT_FACTOR;
            if self.positive_int_present(object, dense_len, mid) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        lo as i64
    }

    /// Only a one-based backing contributes a nonzero dense length. Holes
    /// can still be present in the table's sparse integer map.
    #[inline]
    fn positive_int_present(&self, object: &Object, dense_len: usize, index: usize) -> bool {
        debug_assert!(index > 0);
        let extras = &self.heap.extras_arena;
        if index <= dense_len
            && object
                .element_at_where(
                    object.is_array(),
                    index - 1,
                    extras,
                    &self.heap.element_arena,
                )
                .is_some_and(|v| !v.is_deleted())
        {
            return true;
        }
        object
            .value_key_get(extras, NormalizedKey::Int(index as i64))
            .is_some()
    }
}
