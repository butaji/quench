//! Direct VM fast-path execution for language-neutral `HostIntrinsic` operations.

use super::exact_int::float_to_exact_int64;
use super::wtf16::Units;
use super::*;
use crate::heap::ArrayElements;
use crate::host::HostIntrinsic;
use crate::staged::object_encoding::INLINE_PROPERTY_COUNT;
use std::io::Write;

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

impl Vm {
    /// Attempts to execute a `Native::HostFunction` callee directly via its declared `HostIntrinsic`
    /// without allocating a rooted `NativeContext`. Returns `None` for non-intrinsic or slow paths.
    pub fn try_host_intrinsic(&mut self, callee: Value, args: &[Value]) -> Option<Value> {
        let intrinsic = self.resolve_host_intrinsic(callee)?;
        self.host_intrinsic_value(intrinsic, args)
    }

    /// The value of `intrinsic` over `args` where it answers without a `NativeContext`.
    pub(in crate::vm) fn host_intrinsic_value(
        &mut self,
        intrinsic: HostIntrinsic,
        args: &[Value],
    ) -> Option<Value> {
        self.try_numeric_or_return_intrinsic(intrinsic, args)
            .or_else(|| self.try_container_or_slice_intrinsic(intrinsic, args))
    }

    fn resolve_host_intrinsic(&self, callee: Value) -> Option<HostIntrinsic> {
        let Some(FunctionRecord {
            kind: FunctionKind::Native(Native::HostFunction),
            env,
            ..
        }) = self.function_record(callee)
        else {
            return None;
        };
        let index = env
            .as_int()
            .and_then(|i| usize::try_from(i).ok())
            .or_else(|| self.host_operation_index(*env).map(|i| i as usize))?;
        self.host.host_function_intrinsic(index)
    }

    fn try_numeric_or_return_intrinsic(
        &mut self,
        intrinsic: HostIntrinsic,
        args: &[Value],
    ) -> Option<Value> {
        use crate::staged::math::FloatUnary;
        match intrinsic {
            HostIntrinsic::FloatSqrt => self.intrinsic_float_sqrt(args),
            HostIntrinsic::ExactFloor => self.intrinsic_exact_round(args, FloatUnary::Floor),
            HostIntrinsic::ExactCeil => self.intrinsic_exact_round(args, FloatUnary::Ceil),
            HostIntrinsic::ExactAbs => self.intrinsic_exact_abs(args),
            HostIntrinsic::ReturnMulti => Some(self.set_return_values(args)),
            HostIntrinsic::ReturnMultiIfFirstHolds => self.intrinsic_return_if_first_holds(args),
            HostIntrinsic::TakeExtraReturns => Some(self.intrinsic_take_extra_returns()),
            HostIntrinsic::TakeFirstExtraReturn => Some(self.take_first_extra_return()),
            HostIntrinsic::PackTrailingReturns => self.intrinsic_pack_trailing_returns(args),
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
            HostIntrinsic::StringSliceOneBased => self.intrinsic_string_slice_one_based(args),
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

    fn intrinsic_float_sqrt(&mut self, args: &[Value]) -> Option<Value> {
        let x = self.exact_number_as_f64(*args.first()?)?;
        self.reset_extra_returns_if_set();
        let out = crate::staged::math::float_primitive(crate::staged::math::FloatUnary::Sqrt, x);
        Some(Value::from_float_bits64(out.to_bits()))
    }

    fn intrinsic_exact_round(
        &mut self,
        args: &[Value],
        op: crate::staged::math::FloatUnary,
    ) -> Option<Value> {
        let v = *args.first()?;
        if self.as_exact_int64(v).is_some() {
            self.reset_extra_returns_if_set();
            return Some(v);
        }
        let rounded = crate::staged::math::float_primitive(op, v.as_number()?);
        let out = float_to_exact_int64(rounded).map_or_else(
            || Value::from_float_bits64(rounded.to_bits()),
            |exact| self.exact_int64(exact),
        );
        self.reset_extra_returns_if_set();
        Some(out)
    }

    fn intrinsic_exact_abs(&mut self, args: &[Value]) -> Option<Value> {
        let v = *args.first()?;
        let out = if let Some(exact) = self.as_exact_int64(v) {
            self.exact_int64(exact.wrapping_abs())
        } else {
            let abs = crate::staged::math::float_primitive(
                crate::staged::math::FloatUnary::Abs,
                v.as_number()?,
            );
            Value::from_float_bits64(abs.to_bits())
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
        self.heap
            .alloc_fresh_array(Value::NULL, ArrayElements::from_slice(&extra))
    }

    /// `PackTrailingReturns` of `args`, whose last is the first value of the call before it.
    fn intrinsic_pack_trailing_returns(&mut self, args: &[Value]) -> Option<Value> {
        let (window, extra) = crate::staged::host_rows::trailing_returns(
            args,
            self.last_return_count(),
            &self.call.extra_returns,
        )?;
        let elements = if extra.is_empty() {
            ArrayElements::from_slice(window)
        } else {
            let mut values = smallvec::SmallVec::<[Value; INLINE_PROPERTY_COUNT]>::from_slice(window);
            values.extend_from_slice(extra);
            ArrayElements::from_slice(&values)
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
        match self.next_raw_entry(None, tbl, key) {
            Ok(Some((next_k, next_v))) => Some(self.set_return_values(&[next_k, next_v])),
            Ok(None) => {
                self.reset_extra_returns_if_set();
                Some(Value::UNDEFINED)
            }
            Err(_) => None,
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
        let arr = self.heap.array(tbl)?;
        if !arr.is_one_based()
            || self.has_metatable(arr)
            || arr.has_value_keys()
            || arr.has_indexed_descriptors()
            || arr.is_frozen()
            || self.heap.sparse_length(tbl).is_some()
        {
            return None;
        }
        let border = usize::try_from(self.raw_sequence_border(tbl)).ok()?;
        let next_index = border.checked_add(1)?;
        self.store_validated_array_element(tbl, next_index, val);
        self.reset_extra_returns_if_set();
        Some(Value::UNDEFINED)
    }

    fn intrinsic_sequence_concat_one_based(&mut self, args: &[Value]) -> Option<Value> {
        let bytes = self.build_concat_one_based_bytes(args)?;
        self.reset_extra_returns_if_set();
        Some(self.heap.alloc_ascii_run(&bytes))
    }

    fn build_concat_one_based_bytes(&self, args: &[Value]) -> Option<Vec<u8>> {
        let &tbl = args.first()?;
        let arr = self.heap.array(tbl)?;
        if !arr.is_one_based()
            || self.has_metatable(arr)
            || arr.has_value_keys()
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
        self.collect_concat_range(arr, sep, i_start, i_end)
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
        arr: &crate::heap::ArrayObject,
        sep: &[u8],
        i_start: i64,
        i_end: i64,
    ) -> Option<Vec<u8>> {
        let start = usize::try_from(i_start).ok()?.checked_sub(1)?;
        let end = usize::try_from(i_end).ok()?;
        if end > arr.element_len() {
            return None;
        }
        let mut out = Vec::new();
        for slot in start..end {
            if slot > start {
                out.extend_from_slice(sep);
            }
            let elem = arr.element_at(slot).filter(|v| !v.is_deleted())?;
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
        let s = args[0];
        let len = {
            let text = self.heap.flat_text(s)?;
            let Units::Ascii(bytes) = text.units() else {
                return None;
            };
            bytes.len() as i64
        };
        let i_raw = self.value_to_integer(args[1])?;
        let j_raw = self.concat_bound(args.get(SLICE_END_ARG).copied(), LAST_INDEX_SENTINEL)?;
        let i = resolve_one_based_pos(i_raw, len).max(FIRST_ONE_BASED) as usize;
        let j = resolve_one_based_pos(j_raw, len).min(len).max(0) as usize;
        if i > j {
            self.reset_extra_returns_if_set();
            return Some(self.heap.alloc_ascii_run(b""));
        }
        let start = i - 1;
        let sliced = self.heap.alloc_ascii_derived([s], j - start, |out, [src]| {
            out.copy_from_slice(&src[start..j]);
        })?;
        self.reset_extra_returns_if_set();
        Some(sliced)
    }
}

#[inline]
const fn resolve_one_based_pos(pos: i64, len: i64) -> i64 {
    if pos >= 0 { pos } else { len + pos + 1 }
}
