use crate::heap::BufferState;
use super::*;
use quench_edge::LayoutId;
use crate::heap::BufferState;

/// The index of the third argument, the optional end of a range.
const END_ARGUMENT_INDEX: usize = 2;
/// The width of a swapped pair in `reverse`.
const REVERSE_SWAP_WIDTH: usize = 2;

pub(crate) mod accessors;
mod bulk_operations;
mod copy_slice;
mod geometry;
mod installation;
mod receiver_validation;
mod search_join;
mod sorting;

/// Direct-mapped entries of `TypedArrayGeometryProofs`, by name and prototype (a DataView reads
/// `byteLength` and `byteOffset` through its own): the four geometry names
/// (`length`, `byteLength`, `byteOffset`, `buffer`) a typed array reads through its
/// prototypes' accessors, each under the one prototype chain (a Buffer's or a plain view's)
/// a program mostly reads it from.
const TYPED_ARRAY_GEOMETRY_ENTRIES: usize = 8;

/// That reading `atom` from a typed array whose own shape lacks it, with prototype
/// `prototype`, calls `getter`: every prototype before the holder lacks the name, which the
/// holder keeps as that accessor. Held (`HeldCache`) on the links up to the holder
/// (`Vm::hold_chain`), which a change to one of them, or its death, empties.
#[derive(Clone, Copy)]
struct TypedArrayGeometryProof {
    /// The receiver's layout id (`Object::layout_id`): its own shape, which proved itself
    /// neither a dictionary nor holding the name, and its prototype, one fact compared once.
    layout: LayoutId,
    atom: Atom,
    cell: crate::heap::ChainCell,
    /// The intrinsic accessor's native (`Vm::pure_native_getter`), fixed with the getter.
    native: Native,
}

/// The proof slot of `atom` read from a receiver of layout `layout`: a lookup and the proof
/// it finds share it.
#[inline(always)]
fn geometry_slot(atom: Atom, layout: LayoutId) -> usize {
    const { assert!(TYPED_ARRAY_GEOMETRY_ENTRIES.is_power_of_two()) };
    (atom.index() ^ layout.index()) & (TYPED_ARRAY_GEOMETRY_ENTRIES - 1)
}

#[derive(Default)]
pub(super) struct TypedArrayGeometryProofs(
    [std::cell::RefCell<Option<crate::vm::cache_dependents::HeldCache<TypedArrayGeometryProof>>>;
        TYPED_ARRAY_GEOMETRY_ENTRIES],
);

impl Vm {
    /// `ArrayBuffer.isView(value)`: whether `value` is a typed array or a DataView.
    pub fn is_array_buffer_view(&self, value: Value) -> bool {
        self.heap.get(value).is_some_and(Cell::is_buffer_view)
    }

    pub(super) fn maybe_call_typed_array_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        if native.is_typed_array_method() {
            if native.is_uint8_array_base64_method() {
                return Some(self.typed_array_base64_native(p, native, this, args));
            }
            Some(self.typed_array_native(p, native, this, args))
        } else if native.is_typed_array_iterator() {
            Some(self.array_iterator_native(p, native, this))
        } else {
            None
        }
    }

    #[quench_macros::test_visible]
    pub(super) fn typed_array_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if let Some(result) = self.typed_array_delegated_native(p, native, this, args) {
            return result;
        }
        let buffer = self.validate_typed_array_method(p, native, this)?;
        let length = self.typed_array_length(this).unwrap_or_default();
        self.reject_immutable_backing(p, native, buffer)?;
        match native {
            Native::Uint8ArrayReverse => self.typed_array_reverse(p, this, length),
            Native::Uint8ArrayFill => self.typed_array_fill_native(p, this, args, length),
            Native::Uint8ArrayCopyWithin => self.typed_array_copy_within(p, this, args, length),
            Native::Uint8ArraySet => unreachable!("set handled before common validation"),
            Native::Uint8ArraySubarray => unreachable!("subarray handled before common validation"),
            Native::Uint8ArraySlice => self.typed_array_slice(p, this, args, length, buffer),
            Native::Uint8ArrayIncludes | Native::Uint8ArrayIndexOf => {
                self.typed_array_search(p, native, this, args, length, buffer)
            }
            Native::Uint8ArrayJoin | Native::Uint8ArrayToString => {
                self.typed_array_join(p, native, this, args, length)
            }
            _ => unreachable!(),
        }
    }

    fn typed_array_delegated_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        if native == Native::TypedArrayLastIndexOf {
            return Some(self.typed_array_last_index_of_native(p, this, args));
        }
        if native == Native::TypedArraySort {
            return Some(self.typed_array_sort_native(p, this, args));
        }
        if native == Native::TypedArrayToLocaleString {
            return Some(self.typed_array_to_locale_string(p, this, args));
        }
        if native == Native::Uint8ArraySet {
            return Some(self.typed_array_set_native(p, this, args));
        }
        if native == Native::Uint8ArraySubarray {
            return Some(self.typed_array_subarray_native(p, this, args));
        }
        if matches!(
            native,
            Native::TypedArrayAt
                | Native::TypedArrayToReversed
                | Native::TypedArrayToSorted
                | Native::TypedArrayWith
        ) {
            return Some(self.typed_array_modern_native(p, native, this, args));
        }
        if let Some(array_native) = super::native_rows::shared_array_native(native) {
            return Some(self.typed_array_callback_native(p, array_native, this, args));
        }
        if native == Native::ArrayBufferIsView {
            let value = args.first().copied().unwrap_or(Value::UNDEFINED);
            return Some(Ok(Value::boolean(self.is_array_buffer_view(value))));
        }
        None
    }

    /// Refuses a write of `native` into a typed array whose backing buffer is immutable.
    fn reject_immutable_backing(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        buffer: Value,
    ) -> Result<(), JsError> {
        if matches!(
            native,
            Native::Uint8ArrayReverse | Native::Uint8ArrayFill | Native::Uint8ArrayCopyWithin
        ) && matches!(
            self.heap.get(buffer),
            Some(Cell::ArrayBuffer {
                state: BufferState::Immutable,
                ..
            })
        ) {
            return Err(self.expected_error(p, Expected::TypedArrayBackingBufferIsImmutable));
        }
        Ok(())
    }

    /// `toLocaleString` of a typed array: its elements' locale strings, joined.
    fn typed_array_to_locale_string(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let Some(Cell::TypedArray { buffer, .. }) = self.heap.get(this) else {
            return Err(self.expected_error(p, Expected::TypedArrayReceiverIsInvalid));
        };
        if self.typed_array_out_of_bounds(this) || self.array_buffer_detached(*buffer) {
            return Err(self.expected_error(p, Expected::TypedArrayReceiverIsInvalid));
        }
        let length = self.typed_array_length(this).unwrap_or_default();
        self.array_to_locale_string_with_length(p, this, length, args)
    }

    fn typed_array_reverse(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        length: usize,
    ) -> Result<Value, JsError> {
        for index in 0..length / REVERSE_SWAP_WIDTH {
            let other = length - index - 1;
            let left = self
                .typed_array_get(this, index)
                .unwrap_or(Value::UNDEFINED);
            let right = self
                .typed_array_get(this, other)
                .unwrap_or(Value::UNDEFINED);
            self.typed_array_set(p, this, index, right)?;
            self.typed_array_set(p, this, other, left)?;
        }
        Ok(this)
    }

    /// The end index of `copyWithin`'s range: its third argument, or the length when that is absent or undefined.
    fn typed_array_copy_end(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        length: usize,
    ) -> Result<usize, JsError> {
        let end_arg = args
            .get(END_ARGUMENT_INDEX)
            .filter(|value| !value.is_undefined());
        Ok(match end_arg {
            Some(value) => self.typed_array_relative_index(p, Some(value), length)?,
            None => length,
        })
    }

    fn typed_array_copy_within(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
        length: usize,
    ) -> Result<Value, JsError> {
        let target = self.typed_array_relative_index(p, args.first(), length)?;
        let start = self.typed_array_relative_index(p, args.get(1), length)?;
        let end = self.typed_array_copy_end(p, args, length)?;
        let count = end.saturating_sub(start).min(length - target);
        if count > 0 {
            self.typed_array_validate_current_write(p, this)?;
            let current_length = self.typed_array_length(this).unwrap_or_default();
            let count = count
                .min(current_length.saturating_sub(target))
                .min(current_length.saturating_sub(start));
            let (buffer, offset, width) = match self.heap.get(this) {
                Some(Cell::TypedArray { buffer, object, .. }) => {
                    (*buffer, object.offset, object.native.kind().width())
                }
                _ => unreachable!("typed array receiver was validated"),
            };
            let Some(Cell::ArrayBuffer { bytes, .. }) = self.heap.get_mut(buffer) else {
                unreachable!("typed array backing buffer was validated");
            };
            let from = offset + start * width;
            let to = offset + target * width;
            // Copy backing bytes directly to preserve NaN payloads and overlap.
            if count > 0 {
                bytes.make_mut().copy_within(from..from + count * width, to);
            }
        }
        Ok(this)
    }

    fn typed_array_slice(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
        length: usize,
        buffer: Value,
    ) -> Result<Value, JsError> {
        let begin = self.typed_array_relative_index(p, args.first(), length)?;
        let end_arg = args.get(1).filter(|value| !value.is_undefined());
        let end = self.typed_array_relative_index(p, end_arg, length)?;
        let end = if end_arg.is_none() { length } else { end };
        let start = begin.min(end);
        let count = end.saturating_sub(begin);
        let target = self.typed_array_species_create_for_writing(p, this, count)?;
        let target_buffer = match self.heap.get(target) {
            Some(Cell::TypedArray { buffer, .. }) => *buffer,
            _ => unreachable!("species result was validated as a typed array"),
        };
        let current_length = self.typed_array_length(this).unwrap_or_default();
        if count > 0 && (self.typed_array_out_of_bounds(this) || self.array_buffer_detached(buffer))
        {
            return Err(self.expected_error(p, Expected::TypedArrayReceiverIsInvalid));
        }
        let copy_count = count.min(current_length.saturating_sub(start));
        self.typed_array_copy_slice(p, this, target, target_buffer, buffer, start, copy_count)?;
        Ok(target)
    }

    fn typed_array_modern_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let Some(Cell::TypedArray { buffer, object, .. }) = self.heap.get(this) else {
            return Err(self.expected_error(p, Expected::TypedArrayReceiverIsInvalid));
        };
        let (buffer, kind) = (*buffer, object.native.kind());
        if self.typed_array_out_of_bounds(this) || self.array_buffer_detached(buffer) {
            return Err(self.expected_error(p, Expected::TypedArrayReceiverIsInvalid));
        }
        let length = self.typed_array_length(this).unwrap_or_default();
        if native == Native::TypedArrayAt {
            return self.typed_array_at(p, this, args, length);
        }
        if native == Native::TypedArrayWith {
            return self.typed_array_with(p, this, args, kind, length);
        }
        self.typed_array_sorted_copy(p, native, this, args, kind, length)
    }

    /// `at`: the element at a relative index, `undefined` past either end.
    fn typed_array_at(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
        length: usize,
    ) -> Result<Value, JsError> {
        let index = self.to_number(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let index = crate::units::to_integer_or_infinity(index);
        Ok(crate::staged::typed_elements::element_at(index, length)
            .and_then(|position| self.typed_array_get(this, position))
            .unwrap_or(Value::UNDEFINED))
    }

    /// The value `value` takes as an element of a typed array of `kind`: a BigInt or a Number.
    fn converted_element(
        &mut self,
        p: &ResidualProgram,
        kind: TypedArrayKind,
        value: Value,
    ) -> Result<Value, JsError> {
        if kind.is_bigint() {
            let value = self.to_bigint(p, value)?;
            Ok(self.heap.alloc(Cell::bigint(value)))
        } else {
            Ok(Value::number(self.to_number(p, value)?))
        }
    }

    /// `with`: a copy of the array with the element at a relative index replaced.
    fn typed_array_with(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
        kind: TypedArrayKind,
        length: usize,
    ) -> Result<Value, JsError> {
        let index = self.to_number(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        let index = crate::units::to_integer_or_infinity(index);
        let relative = if index < 0.0 {
            length as f64 + index
        } else {
            index
        };
        let value = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let converted = self.converted_element(p, kind, value)?;
        let current_length = self.typed_array_length(this).unwrap_or_default();
        if relative < 0.0 || relative >= current_length as f64 || !relative.is_finite() {
            return Err(self.range_error(p, "typed array index is out of range".into()));
        }
        let values = (0..length)
            .map(|item| {
                if item == relative as usize {
                    converted
                } else {
                    self.typed_array_get(this, item).unwrap_or(Value::UNDEFINED)
                }
            })
            .collect::<Vec<_>>();
        let target = self.new_typed_array_of_kind(p, kind, length)?;
        for (item, value) in values.into_iter().enumerate() {
            self.typed_array_set(p, target, item, value)?;
        }
        Ok(target)
    }

    /// `toSorted` and `toReversed`: a sorted or reversed copy, built from rooted values.
    fn typed_array_sorted_copy(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
        kind: TypedArrayKind,
        length: usize,
    ) -> Result<Value, JsError> {
        let comparator = args.first().copied().filter(|value| !value.is_undefined());
        if native == Native::TypedArrayToSorted
            && let Some(value) = comparator
            && !self.is_function(value)
        {
            return Err(self.expected_error(p, Expected::SortComparatorIsNotCallable));
        }
        let source = self.heap.root(this);
        let comparator = if native == Native::TypedArrayToSorted {
            comparator.map(|value| self.heap.root(value))
        } else {
            None
        };
        let mut values = Vec::new();
        let mut target = None;
        let outcome = self.sorted_copy_outcome(
            p,
            native,
            source,
            comparator,
            &mut values,
            &mut target,
            kind,
            length,
        );
        self.release_sorted_copy_roots(source, comparator, target, values);
        outcome
    }

    /// Releases the roots a sorted copy held: its target, its sorted elements, its comparator and its source.
    fn release_sorted_copy_roots(
        &mut self,
        source: RootId,
        comparator: Option<RootId>,
        target: Option<RootId>,
        values: Vec<RootId>,
    ) {
        if let Some(target) = target {
            self.heap.release_root(target);
        }
        for value in values {
            self.heap.release_root(value);
        }
        if let Some(root) = comparator {
            self.heap.release_root(root);
        }
        self.heap.release_root(source);
    }

    /// Fills `values` with the source's elements, sorts or reverses them, and writes them into a
    /// new array (`target`), returning it.
    fn sorted_copy_outcome(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        source: RootId,
        comparator: Option<RootId>,
        values: &mut Vec<RootId>,
        target: &mut Option<RootId>,
        kind: TypedArrayKind,
        length: usize,
    ) -> Result<Value, JsError> {
        for index in 0..length {
            let this = self.heap.root_value(source).unwrap();
            let value = self
                .typed_array_get(this, index)
                .unwrap_or(Value::UNDEFINED);
            values.push(self.heap.root(value));
        }
        if native == Native::TypedArrayToReversed {
            values.reverse();
        } else {
            self.typed_array_sort_values(p, values, comparator)?;
        }
        let result = self.new_typed_array_of_kind(p, kind, length)?;
        let result = self.heap.root(result);
        *target = Some(result);
        for (index, value) in values.iter().enumerate() {
            let target = self.heap.root_value(result).unwrap();
            let value = self.heap.root_value(*value).unwrap();
            self.typed_array_set(p, target, index, value)?;
        }
        Ok(self.heap.root_value(result).unwrap())
    }

    fn new_typed_array_of_kind(
        &mut self,
        p: &ResidualProgram,
        kind: TypedArrayKind,
        length: usize,
    ) -> Result<Value, JsError> {
        let name = kind.name();
        self.construct_typed_array_native(p, &[Value::number(length as f64)], kind, name)
    }

    fn typed_array_relative_index(
        &mut self,
        p: &ResidualProgram,
        value: Option<&Value>,
        length: usize,
    ) -> Result<usize, JsError> {
        // An absent argument reads as undefined, whose ToNumber (NaN) resolves to 0.
        value.map_or(Ok(0), |value| self.coerce_relative_index(p, *value, length))
    }

    pub(super) fn uint32_from_value(number: f64) -> u32 {
        crate::value::number_to_u32(number)
    }
}
