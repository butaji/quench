use super::*;

/// The index of the third argument, the optional end of a range.
const END_ARGUMENT_INDEX: usize = 2;
/// The width of a swapped pair in `reverse`.
const REVERSE_SWAP_WIDTH: usize = 2;

mod geometry;
mod installation;
mod bulk_operations;
mod sorting;
mod accessors;
mod receiver_validation;

/// Direct-mapped entries of `TypedArrayGeometryProofs`, by name and prototype (a DataView reads
/// `byteLength` and `byteOffset` through its own): the four geometry names
/// (`length`, `byteLength`, `byteOffset`, `buffer`) a typed array reads through its
/// prototypes' accessors, each under the one prototype chain (a Buffer's or a plain view's)
/// a program mostly reads it from.
const TYPED_ARRAY_GEOMETRY_ENTRIES: usize = 8;

/// That reading `atom` from a typed array whose own shape lacks it, with prototype
/// `prototype`, calls `getter`: every prototype before the holder lacks the name, which the
/// holder keeps as that accessor. Held under the cell of the links up to the holder
/// (`Vm::chain_cell`), which a change to one of them, or its death, retires.
#[derive(Clone, Copy)]
struct TypedArrayGeometryProof {
    /// The receiver's layout id (`Object::layout_id`): its own shape, which proved itself
    /// neither a dictionary nor holding the name, and its prototype, one fact compared once.
    layout: u32,
    atom: Atom,
    cell: crate::heap::ChainCell,
    /// The intrinsic accessor's native (`Vm::pure_native_getter`), fixed with the getter.
    native: Native,
}

/// The proof slot of `atom` read from a receiver of layout `layout`: a lookup and the proof
/// it finds share it.
#[inline(always)]
fn geometry_slot(atom: Atom, layout: u32) -> usize {
    const { assert!(TYPED_ARRAY_GEOMETRY_ENTRIES.is_power_of_two()) };
    ((atom as usize) ^ (layout as usize)) & (TYPED_ARRAY_GEOMETRY_ENTRIES - 1)
}

#[derive(Default)]
pub(super) struct TypedArrayGeometryProofs([std::cell::Cell<Option<TypedArrayGeometryProof>>; TYPED_ARRAY_GEOMETRY_ENTRIES]);

impl Vm {

    /// `ArrayBuffer.isView(value)`: whether `value` is a typed array or a DataView.
    pub fn is_array_buffer_view(&self, value: Value) -> bool {
        matches!(self.heap.get(value), Some(Cell::TypedArray { .. } | Cell::DataView { .. }))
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

    pub(super) fn typed_array_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if native == Native::TypedArrayLastIndexOf {
            return self.typed_array_last_index_of_native(p, this, args);
        }
        if native == Native::TypedArraySort {
            return self.typed_array_sort_native(p, this, args);
        }
        if native == Native::TypedArrayToLocaleString {
            let Some(Cell::TypedArray { buffer, .. }) = self.heap.get(this) else {
                return Err(self.type_error(p, "typed array receiver is invalid".into()));
            };
            if self.typed_array_out_of_bounds(this) || self.array_buffer_detached(*buffer) {
                return Err(self.type_error(p, "typed array receiver is invalid".into()));
            }
            let length = self.typed_array_length(this).unwrap_or_default();
            return self.array_to_locale_string_with_length(p, this, length, args);
        }
        if native == Native::Uint8ArraySet {
            return self.typed_array_set_native(p, this, args);
        }
        if native == Native::Uint8ArraySubarray {
            return self.typed_array_subarray_native(p, this, args);
        }
        if matches!(
            native,
            Native::TypedArrayAt
                | Native::TypedArrayToReversed
                | Native::TypedArrayToSorted
                | Native::TypedArrayWith
        ) {
            return self.typed_array_modern_native(p, native, this, args);
        }
        if let Some(array_native) = super::native_rows::shared_array_native(native) {
            return self.typed_array_callback_native(p, array_native, this, args);
        }
        if native == Native::ArrayBufferIsView {
            let value = args.first().copied().unwrap_or(Value::UNDEFINED);
            return Ok(Value::boolean(self.is_array_buffer_view(value)));
        }
        let buffer = self.validate_typed_array_method(p, native, this)?;
        let length = self.typed_array_length(this).unwrap_or_default();
        if matches!(
            native,
            Native::Uint8ArrayReverse | Native::Uint8ArrayFill | Native::Uint8ArrayCopyWithin
        ) && matches!(
            self.heap.get(buffer),
            Some(Cell::ArrayBuffer {
                immutable: true,
                ..
            })
        ) {
            return Err(self.type_error(p, "typed array backing buffer is immutable".into()));
        }
        match native {
            Native::Uint8ArrayReverse => {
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
            Native::Uint8ArrayFill => self.typed_array_fill_native(p, this, args, length),
            Native::Uint8ArrayCopyWithin => {
                let target = self.typed_array_relative_index(p, args.first(), length)?;
                let start = self.typed_array_relative_index(p, args.get(1), length)?;
                let end_arg = args.get(END_ARGUMENT_INDEX).filter(|value| !value.is_undefined());
                let end = match end_arg {
                    Some(value) => self.typed_array_relative_index(p, Some(value), length)?,
                    None => length,
                };
                let count = end.saturating_sub(start).min(length - target);
                if count > 0 {
                    self.typed_array_validate_current_write(p, this)?;
                    let current_length = self.typed_array_length(this).unwrap_or_default();
                    let count = count
                        .min(current_length.saturating_sub(target))
                        .min(current_length.saturating_sub(start));
                    let (buffer, offset, width) = match self.heap.get(this) {
                        Some(Cell::TypedArray { buffer, object, .. }) => (*buffer, object.offset, object.native.kind().width()),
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
            Native::Uint8ArraySet => unreachable!("set handled before common validation"),
            Native::Uint8ArraySubarray => unreachable!("subarray handled before common validation"),
            Native::Uint8ArraySlice => {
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
                if count > 0
                    && (self.typed_array_out_of_bounds(this) || self.array_buffer_detached(buffer))
                {
                    return Err(self.type_error(p, "typed array receiver is invalid".into()));
                }
                let copy_count = count.min(current_length.saturating_sub(start));
                let source_kind = self.typed_array_kind(this).unwrap();
                if copy_count > 0 && self.typed_array_kind(target) == Some(source_kind) {
                    let source_offset =
                        self.typed_array_byte_offset(this).unwrap() + start * source_kind.width();
                    let target_offset = self.typed_array_byte_offset(target).unwrap();
                    let byte_count = copy_count * source_kind.width();
                    if buffer == target_buffer {
                        let Some(Cell::ArrayBuffer { bytes, .. }) = self.heap.get_mut(buffer)
                        else {
                            unreachable!("validated typed array backing buffer");
                        };
                        let mut bytes = bytes.make_mut();
                        // Slice copies forward even when species returns an overlapping view.
                        for index in 0..byte_count {
                            bytes[target_offset + index] = bytes[source_offset + index];
                        }
                    } else {
                        let Some(Cell::ArrayBuffer { bytes, .. }) = self.heap.get(buffer) else {
                            unreachable!("validated typed array backing buffer");
                        };
                        let source_bytes = bytes.read()[source_offset..source_offset + byte_count].to_vec();
                        let Some(Cell::ArrayBuffer { bytes, .. }) =
                            self.heap.get_mut(target_buffer)
                        else {
                            unreachable!("validated species backing buffer");
                        };
                        bytes.make_mut()[target_offset..target_offset + byte_count]
                            .copy_from_slice(&source_bytes);
                    }
                } else {
                    for index in 0..copy_count {
                        let value = self
                            .typed_array_get(this, start + index)
                            .unwrap_or(Value::UNDEFINED);
                        self.typed_array_set(p, target, index, value)?;
                    }
                }
                Ok(target)
            }
            Native::Uint8ArrayIncludes | Native::Uint8ArrayIndexOf => {
                if length == 0 {
                    return Ok(if native == Native::Uint8ArrayIncludes {
                        Value::FALSE
                    } else {
                        Value::number(-1.0)
                    });
                }
                let search = args.first().copied().unwrap_or(Value::UNDEFINED);
                let from = self.typed_array_relative_index(p, args.get(1), length)?;
                let invalid_view =
                    self.typed_array_out_of_bounds(this) || self.array_buffer_detached(buffer);
                if native == Native::Uint8ArrayIndexOf && invalid_view {
                    return Ok(Value::number(-1.0));
                }
                let current_length = if native == Native::Uint8ArrayIncludes {
                    length
                } else {
                    self.typed_array_length(this)
                        .unwrap_or_default()
                        .min(length)
                };
                // A Number search over a Number kind is the staged search over the elements
                // (`typed_array_find_number`); any other search takes the general comparison.
                let found = match search.as_number() {
                    Some(number) if self.typed_array_kind(this).is_some_and(|kind| !kind.is_bigint()) => {
                        self.typed_array_find_number(this, from, current_length, number, native == Native::Uint8ArrayIncludes)
                    }
                    _ => (from..current_length).find(|index| {
                        let Some(value) = self.typed_array_get(this, *index) else {
                            return false;
                        };
                        if native == Native::Uint8ArrayIncludes {
                            self.same_value_zero(value, search)
                        } else {
                            self.strict_equal(value, search)
                        }
                    }),
                };
                if native == Native::Uint8ArrayIncludes {
                    Ok(if found.is_some() {
                        Value::TRUE
                    } else {
                        Value::FALSE
                    })
                } else {
                    Ok(Value::number(found.map_or(-1.0, |index| index as f64)))
                }
            }
            Native::Uint8ArrayJoin | Native::Uint8ArrayToString => {
                let separator = if native == Native::Uint8ArrayToString {
                    ",".to_owned()
                } else {
                    match args.first().copied() {
                        Some(value) if !value.is_undefined() => self.to_string(p, value)?,
                        None => ",".to_owned(),
                        Some(_) => ",".to_owned(),
                    }
                };
                let mut result = String::new();
                for index in 0..length {
                    if index > 0 {
                        result.push_str(&separator);
                    }
                    let value = self
                        .typed_array_get(this, index)
                        .unwrap_or(Value::UNDEFINED);
                    if value.is_null() || value.is_undefined() {
                        continue;
                    }
                    result.push_str(&self.to_string(p, value)?);
                }
                Ok(self.heap.alloc_string(result.into()))
            }
            _ => unreachable!(),
        }
    }

    fn typed_array_modern_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let Some(Cell::TypedArray { buffer, object, .. }) = self.heap.get(this) else {
            return Err(self.type_error(p, "typed array receiver is invalid".into()));
        };
        let (buffer, kind) = (*buffer, object.native.kind());
        if self.typed_array_out_of_bounds(this) || self.array_buffer_detached(buffer) {
            return Err(self.type_error(p, "typed array receiver is invalid".into()));
        }
        let length = self.typed_array_length(this).unwrap_or_default();
        if native == Native::TypedArrayAt {
            let index = self.to_number(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
            let index = crate::units::to_integer_or_infinity(index);
            return Ok(crate::staged::typed_elements::element_at(index, length)
                .and_then(|position| self.typed_array_get(this, position))
                .unwrap_or(Value::UNDEFINED));
        }
        if native == Native::TypedArrayWith {
            let index = self.to_number(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
            let index = crate::units::to_integer_or_infinity(index);
            let relative = if index < 0.0 {
                length as f64 + index
            } else {
                index
            };
            let value = args.get(1).copied().unwrap_or(Value::UNDEFINED);
            let converted = if kind.is_bigint()
            {
                let value = self.to_bigint(p, value)?;
                self.heap.alloc(Cell::bigint(value))
            } else {
                Value::number(self.to_number(p, value)?)
            };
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
            return Ok(target);
        }

        let comparator = args.first().copied().filter(|value| !value.is_undefined());
        if native == Native::TypedArrayToSorted
            && let Some(value) = comparator
            && !self.is_function(value)
        {
            return Err(self.type_error(p, "sort comparator is not callable".into()));
        }
        let source = self.heap.root(this);
        let comparator = if native == Native::TypedArrayToSorted {
            comparator.map(|value| self.heap.root(value))
        } else {
            None
        };
        let mut values = Vec::new();
        let mut target = None;
        let outcome = (|| {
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
                self.typed_array_sort_values(p, &mut values, comparator)?;
            }
            let result = self.new_typed_array_of_kind(p, kind, length)?;
            let result = self.heap.root(result);
            target = Some(result);
            for (index, value) in values.iter().enumerate() {
                let target = self.heap.root_value(result).unwrap();
                let value = self.heap.root_value(*value).unwrap();
                self.typed_array_set(p, target, index, value)?;
            }
            Ok(self.heap.root_value(result).unwrap())
        })();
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
        outcome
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
        value.map_or(Ok(0), |value| self.to_relative_index(p, *value, length))
    }

    pub(super) fn uint32_from_value(number: f64) -> u32 {
        crate::value::number_to_u32(number)
    }
}
