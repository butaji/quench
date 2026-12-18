//! One-based sequence intrinsic fast paths (`table.insert`, `table.remove`, `table.unpack`,
//! `table.concat`) over plain sequence objects.

use super::super::wtf16::Units;
use super::super::*;
use std::io::Write;

const APPEND_ARG_COUNT: usize = 2;
const CONCAT_MAX_ARGS: usize = 4;
const CONCAT_SEP_ARG: usize = 1;
const CONCAT_START_ARG: usize = 2;
const CONCAT_END_ARG: usize = 3;
pub(super) const FIRST_ONE_BASED: i64 = 1;
/// `table.remove(t [, pos])` takes at most the table and the position.
const SEQUENCE_REMOVE_MAX_ARGS: usize = 1;
/// `table.unpack(t [, i [, j]])` takes at most the table and two bounds.
const SEQUENCE_UNPACK_MAX_ARGS: usize = 2;

/// A dense hole reads as `undefined`: the element store's deleted marker never escapes a read.
fn hole_as_undefined(value: Value) -> Value {
    if value.is_deleted() {
        Value::UNDEFINED
    } else {
        value
    }
}

impl Vm {
    fn is_plain_one_based_object(&self, tbl: Value, obj: &crate::heap::Object) -> bool {
        obj.is_one_based_array(&self.heap.extras_arena, &self.heap.element_arena)
            && !self.has_metatable(obj)
            && !self.heap.object_has_value_keys(tbl)
            && !obj.has_indexed_descriptors(&self.heap.extras_arena)
            && !obj.is_frozen(&self.heap.extras_arena)
            && self.heap.sparse_length(tbl).is_none()
    }

    fn one_based_append_layout(&self, tbl: Value) -> Option<(bool, usize, usize)> {
        let obj = self.heap.object(tbl)?;
        if !self.is_plain_one_based_object(tbl, obj) {
            return None;
        }
        let is_array = obj.is_array();
        let dense_len = obj.element_len_where(is_array, &self.heap.extras_arena, &self.heap.element_arena);
        let border = usize::try_from(self.raw_sequence_border(tbl)).ok()?;
        Some((is_array, dense_len, border))
    }

    pub(super) fn intrinsic_sequence_append_one_based(&mut self, args: &[Value]) -> Option<Value> {
        if args.len() != APPEND_ARG_COUNT || args[1].is_undefined() {
            return None;
        }
        let (tbl, val) = (args[0], args[1]);
        let (is_array, dense_len, border) = self.one_based_append_layout(tbl)?;
        let next_index = border.checked_add(1)?;
        if is_array {
            self.store_validated_array_element(tbl, next_index, val);
        } else if border != dense_len {
            return None;
        } else {
            self.heap.grow_object_elements_with(tbl, val, |edge| edge.push_element(val))?;
        }
        self.reset_extra_returns_if_set();
        Some(Value::UNDEFINED)
    }

    /// The element count of `tbl` when it is a plain one-based sequence whose border is its
    /// whole dense run, with no metatable, value keys, sparse or indexed descriptors, and no
    /// frozen or sealed state; anything else is the host's to run.
    fn plain_one_based_sequence(&self, tbl: Value) -> Option<usize> {
        let obj = self.heap.object(tbl)?;
        if !self.is_plain_one_based_object(tbl, obj) || !obj.is_extensible(&self.heap.extras_arena) {
            return None;
        }
        let is_array = obj.is_array();
        let border = usize::try_from(self.raw_sequence_border(tbl)).ok()?;
        (border == obj.element_len_where(is_array, &self.heap.extras_arena, &self.heap.element_arena))
            .then_some(border)
    }

    /// `table.remove(t, pos)` of a plain sequence with `1 <= pos <= #t`: the element at `pos` is
    /// taken out and the run after it moves down by one in a single memmove.
    pub(super) fn intrinsic_sequence_remove_one_based(&mut self, args: &[Value]) -> Option<Value> {
        let (&tbl, rest) = args.split_first()?;
        if rest.len() > SEQUENCE_REMOVE_MAX_ARGS {
            return None;
        }
        let len = self.plain_one_based_sequence(tbl)?;
        if self.heap.object(tbl)?.is_inline_array_elements() {
            return None;
        }
        let pos = match rest.first() {
            None => i64::try_from(len).ok()?,
            Some(&value) => self.as_exact_int64(value)?,
        };
        let index = usize::try_from(pos.checked_sub(FIRST_ONE_BASED)?).ok()?;
        if index >= len {
            return None;
        }
        let taken = self.heap.object_mutation(tbl)?.remove_element(index);
        Some(self.set_return_values(&[hole_as_undefined(taken)]))
    }

    /// `table.unpack(t, i, j)` of a plain sequence with `1 <= i` and `j <= #t`: its values, as
    /// the call's returns, in one pass over the element slots.
    pub(super) fn intrinsic_sequence_unpack_one_based(&mut self, args: &[Value]) -> Option<Value> {
        let (&tbl, rest) = args.split_first()?;
        if rest.len() > SEQUENCE_UNPACK_MAX_ARGS {
            return None;
        }
        let len = i64::try_from(self.plain_one_based_sequence(tbl)?).ok()?;
        let start = match rest.first() {
            None => FIRST_ONE_BASED,
            Some(&value) => self.as_exact_int64(value)?,
        };
        let end = match rest.get(1) {
            None => len,
            Some(&value) => self.as_exact_int64(value)?,
        };
        if start < FIRST_ONE_BASED || end > len {
            return None;
        }
        let obj = self.heap.object(tbl)?;
        let is_array = obj.is_array();
        let values: Vec<Value> = (start..=end)
            .map(|index| {
                let slot = usize::try_from(index - FIRST_ONE_BASED).unwrap_or(0);
                hole_as_undefined(
                    obj.element_at_where(is_array, slot, &self.heap.extras_arena, &self.heap.element_arena)
                        .unwrap_or(Value::UNDEFINED),
                )
            })
            .collect();
        Some(self.set_return_values(&values))
    }

    pub(super) fn intrinsic_sequence_concat_one_based(&mut self, args: &[Value]) -> Option<Value> {
        let bytes = self.build_concat_one_based_bytes(args)?;
        self.reset_extra_returns_if_set();
        Some(self.heap.alloc_ascii_run(&bytes))
    }

    fn build_concat_one_based_bytes(&self, args: &[Value]) -> Option<Vec<u8>> {
        let &tbl = args.first()?;
        let obj = self.heap.object(tbl)?;
        if !obj.is_one_based_array(&self.heap.extras_arena, &self.heap.element_arena)
            || self.has_metatable(obj)
            || self.heap.object_has_value_keys(tbl)
            || self.heap.sparse_length(tbl).is_some()
        {
            return None;
        }
        let sep_text = match args.get(CONCAT_SEP_ARG).copied() {
            Some(v) if !v.is_undefined() && !v.is_null() => Some(self.heap.flat_text(v)?),
            _ => None,
        };
        let sep = match sep_text.as_ref().map(|text| text.units()) {
            None => &[][..],
            Some(Units::Ascii(bytes)) => bytes,
            Some(_) => return None,
        };
        let (i_start, i_end) = self.concat_bounds(args, tbl)?;
        if i_start > i_end {
            return Some(Vec::new());
        }
        self.collect_concat_range(obj, sep, i_start, i_end)
    }

    fn concat_bounds(&self, args: &[Value], tbl: Value) -> Option<(i64, i64)> {
        if args.len() > CONCAT_MAX_ARGS {
            return None;
        }
        let i_start = self.concat_bound(args.get(CONCAT_START_ARG).copied(), FIRST_ONE_BASED)?;
        let i_end = self.concat_bound_or_border(args.get(CONCAT_END_ARG).copied(), tbl)?;
        Some((i_start, i_end))
    }

    pub(super) fn concat_bound(&self, arg: Option<Value>, default: i64) -> Option<i64> {
        match arg {
            None => Some(default),
            Some(v) if v.is_undefined() || v.is_null() => Some(default),
            Some(v) => self.value_to_integer(v),
        }
    }

    fn concat_bound_or_border(&self, arg: Option<Value>, tbl: Value) -> Option<i64> {
        match arg {
            None => Some(self.raw_sequence_border(tbl)),
            Some(v) if v.is_undefined() || v.is_null() => Some(self.raw_sequence_border(tbl)),
            Some(v) => self.value_to_integer(v),
        }
    }

    fn collect_concat_range(
        &self,
        obj: &crate::heap::Object,
        sep: &[u8],
        i_start: i64,
        i_end: i64,
    ) -> Option<Vec<u8>> {
        let start = usize::try_from(i_start).ok()?.checked_sub(1)?;
        let end = usize::try_from(i_end).ok()?;
        let is_array = obj.is_array();
        if end > obj.element_len_where(is_array, &self.heap.extras_arena, &self.heap.element_arena) {
            return None;
        }
        let mut out = Vec::new();
        for slot in start..end {
            if slot > start {
                out.extend_from_slice(sep);
            }
            let elem = obj
                .element_at_where(is_array, slot, &self.heap.extras_arena, &self.heap.element_arena)
                .filter(|v| !v.is_deleted())?;
            if let Some(text) = self.heap.flat_text(elem) {
                let Units::Ascii(bytes) = text.units() else {
                    return None;
                };
                out.extend_from_slice(bytes);
            } else {
                let exact = self.as_exact_int64(elem)?;
                let _ = write!(out, "{exact}");
            }
        }
        Some(out)
    }
}
