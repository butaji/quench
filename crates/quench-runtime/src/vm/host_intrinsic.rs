//! Direct VM fast-path execution for language-neutral `HostIntrinsic` operations.

use crate::staged::host_rows::ExactUnary;
use super::wtf16::Units;
use super::*;
use crate::heap::ArrayElements;
use crate::host::HostIntrinsic;
use crate::staged::object_encoding::INLINE_PROPERTY_COUNT;
mod sequence;
mod string_fast;

use sequence::FIRST_ONE_BASED;

const SLICE_MIN_ARGS: usize = 2;
const SLICE_MAX_ARGS: usize = 3;
const SLICE_END_ARG: usize = 2;
const LAST_INDEX_SENTINEL: i64 = -1;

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

    /// The host function a call site may link once (`link_leaf_host_call` in the lane):
    /// `callee`'s host operation index, where it is a leaf (`Host::host_function_runs_no_guest_code`)
    /// or a `HostIntrinsic` with a VM fast path, and the index fits a call link.
    pub fn linkable_leaf_host(&self, callee: Value) -> Option<u16> {
        let record = self.function_record(callee)?;
        let FunctionKind::Native(Native::HostFunction) = record.kind() else {
            return None;
        };
        let index = self.host_operation_index(record.env)? as usize;
        let leaf = self.host.host_function_runs_no_guest_code(index)
            || self
                .host
                .host_function_intrinsic(index)
                .is_some_and(HostIntrinsic::has_vm_fast_path);
        leaf.then(|| u16::try_from(index).ok())
            .flatten()
            .filter(|&link| link != crate::vm::engine_types::NO_CALL_LINK)
    }

    /// A call of `callee` at a site linked to host operation `index` (`linkable_leaf_host`):
    /// `None` where the callee differs or a non-leaf intrinsic declines (falling back to
    /// `resolve_native_call_miss`), else the intrinsic or `leaf_host_value` result (`Some(None)`
    /// where a leaf raises).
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
        let op = usize::from(index);
        if let Some(intrinsic) = self.host.host_function_intrinsic(op).filter(|i| i.has_vm_fast_path())
            && let Some(value) = self.host_intrinsic_value(intrinsic, args)
        {
            return Some(Some(value));
        }
        if !self.host.host_function_runs_no_guest_code(op) {
            return None;
        }
        Some(self.leaf_host_value(op, receiver, args))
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

    /// `setmetatable(table, metatable)` of a table when no `__metatable` hook is installed (or
    /// the table has no metatable yet), to a table or nil: the table back. Anything else is the host's.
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
            && self.object_data(target).is_some_and(|data| {
                !self.has_metatable(data)
                    || !self.meta_hook_installed(super::meta_hooks::MetaHook::Metatable)
            });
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
