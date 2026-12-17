//! Direct VM fast-path execution for language-neutral `HostIntrinsic` operations.

use crate::staged::host_rows::ExactUnary;
use super::wtf16::Units;
use super::*;
use crate::heap::ArrayElements;
use crate::host::HostIntrinsic;
use crate::staged::object_encoding::INLINE_PROPERTY_COUNT;
use std::io::Write;

mod string_fast;

const APPEND_ARG_COUNT: usize = 2;
const CONCAT_MAX_ARGS: usize = 4;
const CONCAT_SEP_ARG: usize = 1;
const CONCAT_START_ARG: usize = 2;
const CONCAT_END_ARG: usize = 3;
const SLICE_MIN_ARGS: usize = 2;
const SLICE_MAX_ARGS: usize = 3;
const SLICE_END_ARG: usize = 2;
const FIRST_ONE_BASED: i64 = 1;
const LAST_INDEX_SENTINEL: i64 = -1;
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
    /// The value of a `Native::HostFunction` callee's call made in place, over the caller's `args`, without a native
    /// activation: its declared `HostIntrinsic` where that answers, else the callback of a leaf
    /// (`Host::host_function_runs_no_guest_code`, `leaf_host_value`). `None` for any other host function, or where
    /// the call would raise: the caller then makes the activated call, which raises (a leaf changed nothing).
    pub fn host_value_in_place(&mut self, callee: Value, receiver: Value, args: &[Value]) -> Option<Value> {
        let record = self.function_record(callee)?;
        let FunctionKind::Native(Native::HostFunction) = record.kind() else {
            return None;
        };
        let index = self.host_operation_index(record.env)? as usize;
        if let Some(intrinsic) = self.host.host_function_intrinsic(index)
            && let Some(value) = self.host_intrinsic_value(intrinsic, args)
        {
            return Some(value);
        }
        if !self.host.host_function_runs_no_guest_code(index) {
            return None;
        }
        self.leaf_host_value(index, receiver, args)
    }

    /// The leaf host function a call site may link once (`link_leaf_host_call` in the lane):
    /// `callee`'s host operation index, where it is a leaf (`Host::host_function_runs_no_guest_code`)
    /// with no runtime intrinsic, so its every call is `leaf_host_value`, and the index fits a
    /// call link.
    pub fn linkable_leaf_host(&self, callee: Value) -> Option<u16> {
        let record = self.function_record(callee)?;
        let FunctionKind::Native(Native::HostFunction) = record.kind() else {
            return None;
        };
        let index = self.host_operation_index(record.env)? as usize;
        let leaf = self.host.host_function_intrinsic(index).is_none()
            && self.host.host_function_runs_no_guest_code(index);
        leaf.then(|| u16::try_from(index).ok())
            .flatten()
            .filter(|&link| link != crate::vm::engine_types::NO_CALL_LINK)
    }

    /// A call of `callee` at a site linked to leaf host function `index` (`linkable_leaf_host`):
    /// `None` where the callee is another function, else the leaf's value as `leaf_host_value`
    /// gives it (`None` where it raises).
    #[inline]
    pub fn linked_leaf_host_value(
        &mut self,
        callee: Value,
        index: u16,
        receiver: Value,
        args: &[Value],
    ) -> Option<Option<Value>> {
        let record = self.function_record(callee)?;
        let FunctionKind::Native(Native::HostFunction) = record.kind() else {
            return None;
        };
        if self.host_operation_index(record.env)? != u32::from(index) {
            return None;
        }
        Some(self.leaf_host_value(usize::from(index), receiver, args))
    }

    /// The value of `intrinsic` over `args` where it answers without a `NativeContext`.
    #[inline(never)]
    pub(in crate::vm) fn host_intrinsic_value(
        &mut self,
        intrinsic: HostIntrinsic,
        args: &[Value],
    ) -> Option<Value> {
        self.try_numeric_or_return_intrinsic(intrinsic, args)
            .or_else(|| self.try_container_or_slice_intrinsic(intrinsic, args))
    }

    fn resolve_host_intrinsic(&self, callee: Value) -> Option<HostIntrinsic> {
        let record = self.function_record(callee)?;
        let FunctionKind::Native(Native::HostFunction) = record.kind() else {
            return None;
        };
        let index = self.host_operation_index(record.env)?;
        self.host.host_function_intrinsic(index as usize)
    }

    fn try_numeric_or_return_intrinsic(
        &mut self,
        intrinsic: HostIntrinsic,
        args: &[Value],
    ) -> Option<Value> {
        if let Some(op) = ExactUnary::from_intrinsic(intrinsic) {
            return self.intrinsic_exact_unary(args, op);
        }
        match intrinsic {
            HostIntrinsic::ReturnMulti => Some(self.set_return_values(args)),
            HostIntrinsic::ReturnMultiIfFirstHolds => self.intrinsic_return_if_first_holds(args),
            HostIntrinsic::TakeExtraReturns => Some(self.intrinsic_take_extra_returns()),
            HostIntrinsic::TakeFirstExtraReturn => Some(self.take_first_extra_return()),
            HostIntrinsic::PackTrailingReturns => self.intrinsic_pack_trailing_returns(args),
            HostIntrinsic::FloatRemainderTruncated => self.intrinsic_float_remainder(args),
            HostIntrinsic::FloatSplit => self.intrinsic_float_split(args),
            _ => None,
        }
    }

    /// The values returned where the first holds: is neither undefined, null nor false.
    fn intrinsic_return_if_first_holds(&mut self, args: &[Value]) -> Option<Value> {
        let first = *args.first()?;
        (!first.is_undefined() && !first.is_null() && first != Value::FALSE)
            .then(|| self.set_return_values(args))
    }

    fn try_container_or_slice_intrinsic(
        &mut self,
        intrinsic: HostIntrinsic,
        args: &[Value],
    ) -> Option<Value> {
        match intrinsic {
            HostIntrinsic::RawNext => self.intrinsic_raw_next(args),
            HostIntrinsic::SequenceConcatOneBased => self.intrinsic_sequence_concat_one_based(args),
            HostIntrinsic::SequenceAppendOneBased => self.intrinsic_sequence_append_one_based(args),
            HostIntrinsic::SequenceRemoveOneBased => self.intrinsic_sequence_remove_one_based(args),
            HostIntrinsic::SequenceUnpackOneBased => self.intrinsic_sequence_unpack_one_based(args),
            HostIntrinsic::StringSliceOneBased => self.intrinsic_string_slice_one_based(args),
            HostIntrinsic::RestCount => self.intrinsic_rest_count(args),
            HostIntrinsic::RestFrom => self.intrinsic_rest_from(args),
            _ => self.try_scalar_intrinsic(intrinsic, args),
        }
    }

    /// The string and meta intrinsics that `try_container_or_slice_intrinsic` leaves.
    fn try_scalar_intrinsic(&mut self, intrinsic: HostIntrinsic, args: &[Value]) -> Option<Value> {
        match intrinsic {
            HostIntrinsic::StringLen => self.intrinsic_string_len(args),
            HostIntrinsic::StringByte => self.intrinsic_string_byte(args),
            HostIntrinsic::StringChar => self.intrinsic_string_char(args),
            HostIntrinsic::StringRep => self.intrinsic_string_rep(args),
            HostIntrinsic::SetMetaDescriptor => self.intrinsic_set_meta_descriptor(args),
            _ => None,
        }
    }

    /// `setmetatable(table, metatable)` of a table with no metatable yet, which no `__metatable`
    /// field can protect, to a table or nil: the table back. Anything else is the host's.
    fn intrinsic_set_meta_descriptor(&mut self, args: &[Value]) -> Option<Value> {
        let [target, meta] = *args else {
            return None;
        };
        let table = |value| {
            self.value_type(value) == crate::ValueType::Object
                && !matches!(self.heap.get(value), Some(Cell::Coroutine(_)))
        };
        let admitted = table(target)
            && (meta.is_undefined() || meta.is_null() || table(meta))
            && self
                .object_data(target)
                .is_some_and(|data| !self.has_metatable(data));
        if !admitted {
            return None;
        }
        self.set_meta_descriptor(target, meta).ok()?;
        self.reset_extra_returns_if_set();
        Some(target)
    }

    fn intrinsic_exact_unary(&mut self, args: &[Value], op: ExactUnary) -> Option<Value> {
        use crate::staged::host_rows::ParsedNumber;
        let v = *args.first()?;
        let exact = self.as_exact_int64(v);
        let number = match exact {
            Some(n) => ParsedNumber::Int(n),
            None => ParsedNumber::Float(v.as_number()?),
        };
        let out = match op.apply(number) {
            ParsedNumber::Int(n) if exact == Some(n) => v,
            ParsedNumber::Int(n) => self.exact_int64(n),
            ParsedNumber::Float(n) => Value::from_float_bits64(n.to_bits()),
        };
        self.reset_extra_returns_if_set();
        Some(out)
    }

    fn intrinsic_take_extra_returns(&mut self) -> Value {
        let extra = self.take_extra_returns();
        if extra.is_empty() {
            return self.hole_array_with_origin(0, false);
        }
        if extra.len() <= INLINE_PROPERTY_COUNT {
            let mut inline = [Value::DELETED; INLINE_PROPERTY_COUNT];
            inline[..extra.len()].copy_from_slice(&extra);
            if let Some(arr) = self.heap.alloc_fresh_inline_array(Value::NULL, inline, false) {
                return arr;
            }
        }
        let elements = ArrayElements::from_slice(&mut self.heap.element_arena, &extra);
        self.heap.alloc_fresh_array(Value::NULL, elements)
    }

    /// A trailing pack whose result consists of the unchanged argument window.
    /// With one return the channel is already reset, so a failed consumer can
    /// still execute the original pack with all of its inputs intact.
    #[inline]
    pub fn borrowed_return_window<'a>(&self, callee: Value, args: &'a [Value]) -> Option<&'a [Value]> {
        if self.last_return_count() != 1
            || args.is_empty()
            || self.resolve_host_intrinsic(callee)? != HostIntrinsic::PackTrailingReturns
        {
            return None;
        }
        Some(args)
    }

    /// `PackTrailingReturns` of `args`, whose last is the first value of the call before it.
    fn intrinsic_pack_trailing_returns(&mut self, args: &[Value]) -> Option<Value> {
        let (window, extra) = crate::staged::host_rows::trailing_returns(
            args,
            self.last_return_count(),
            &self.call.extra_returns,
        )?;
        let elements = if extra.is_empty() {
            ArrayElements::from_slice(&mut self.heap.element_arena, window)
        } else {
            let mut values = smallvec::SmallVec::<[Value; INLINE_PROPERTY_COUNT]>::from_slice(window);
            values.extend_from_slice(extra);
            ArrayElements::from_slice(&mut self.heap.element_arena, &values)
        };
        self.reset_extra_returns_if_set();
        // The array the host function makes (`NativeContext::create_indexed_table`): a zero-based
        // Array, which the spread call (`CallArray`) reads as its argument list.
        let prototype = self.array_prototype_for_realm(self.realm.globals);
        Some(self.heap.alloc_fresh_array(prototype, elements))
    }

    fn intrinsic_raw_next(&mut self, args: &[Value]) -> Option<Value> {
        let tbl = *args.first()?;
        if tbl == self.realm.globals || self.object_data(tbl).is_none() {
            return None;
        }
        let key = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        match self.try_next_raw_entry(tbl, key)? {
            Some((next_k, next_v)) => Some(self.set_return_values(&[next_k, next_v])),
            None => {
                self.reset_extra_returns_if_set();
                Some(Value::UNDEFINED)
            }
        }
    }

    fn intrinsic_sequence_append_one_based(&mut self, args: &[Value]) -> Option<Value> {
        if args.len() != APPEND_ARG_COUNT {
            return None;
        }
        let (tbl, val) = (args[0], args[1]);
        if val.is_undefined() {
            return None;
        }
        let obj = self.heap.object(tbl)?;
        if !obj.is_one_based_array(&self.heap.extras_arena, &self.heap.element_arena)
            || self.has_metatable(obj)
            || self.heap.object_has_value_keys(tbl)
            || obj.has_indexed_descriptors(&self.heap.extras_arena)
            || obj.is_frozen(&self.heap.extras_arena)
            || self.heap.sparse_length(tbl).is_some()
        {
            return None;
        }
        let is_array = obj.is_array();
        let dense_len = obj.element_len_where(is_array, &self.heap.extras_arena, &self.heap.element_arena);
        let border = usize::try_from(self.raw_sequence_border(tbl)).ok()?;
        let next_index = border.checked_add(1)?;
        if is_array {
            self.store_validated_array_element(tbl, next_index, val);
        } else {
            if border != dense_len {
                return None;
            }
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
        if !obj.is_one_based_array(&self.heap.extras_arena, &self.heap.element_arena)
            || self.has_metatable(obj)
            || self.heap.object_has_value_keys(tbl)
            || obj.has_indexed_descriptors(&self.heap.extras_arena)
            || obj.is_frozen(&self.heap.extras_arena)
            || !obj.is_extensible(&self.heap.extras_arena)
            || self.heap.sparse_length(tbl).is_some()
        {
            return None;
        }
        let is_array = obj.is_array();
        let border = usize::try_from(self.raw_sequence_border(tbl)).ok()?;
        (border == obj.element_len_where(is_array, &self.heap.extras_arena, &self.heap.element_arena))
            .then_some(border)
    }

    /// `table.remove(t, pos)` of a plain sequence with `1 <= pos <= #t`: the element at `pos` is
    /// taken out and the run after it moves down by one in a single memmove.
    fn intrinsic_sequence_remove_one_based(&mut self, args: &[Value]) -> Option<Value> {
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
    fn intrinsic_sequence_unpack_one_based(&mut self, args: &[Value]) -> Option<Value> {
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

    fn intrinsic_sequence_concat_one_based(&mut self, args: &[Value]) -> Option<Value> {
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

    fn concat_bound(&self, arg: Option<Value>, default: i64) -> Option<i64> {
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

    fn intrinsic_string_slice_one_based(&mut self, args: &[Value]) -> Option<Value> {
        if !(SLICE_MIN_ARGS..=SLICE_MAX_ARGS).contains(&args.len()) {
            return None;
        }
        let first = self.value_to_integer(args[1])?;
        let last = self.concat_bound(args.get(SLICE_END_ARG).copied(), LAST_INDEX_SENTINEL)?;
        let sliced = self.heap.alloc_string_slice(args[0], |units| {
            let Units::Ascii(bytes) = units else {
                return None;
            };
            let len = bytes.len() as i64;
            let start = resolve_one_based_pos(first, len).max(FIRST_ONE_BASED) - FIRST_ONE_BASED;
            let end = resolve_one_based_pos(last, len).clamp(0, len);
            Some(start.min(end) as usize..end as usize)
        })?;
        self.reset_extra_returns_if_set();
        Some(sliced)
    }
}

#[inline]
const fn resolve_one_based_pos(pos: i64, len: i64) -> i64 {
    if pos >= 0 { pos } else { len + pos + 1 }
}
