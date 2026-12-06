use super::property_key::PropertyKey;
use super::*;

mod buffer_transfer;
mod installation;
mod resizable_views;

/// The caller owns the diagnostic, while conversion and index bounds stay shared.
pub(super) enum BufferIndexUse {
    ArrayBufferLength,
    TypedArrayByteOffset,
}

impl Vm {
    /// Object identity and shared data-block identity are distinct facts.
    pub(super) fn array_buffers_share_data_block(&self, left: Value, right: Value) -> bool {
        if left == right {
            return true;
        }
        let backing = |v| match self.core.heap.get(v) {
            Some(Cell::ArrayBuffer {
                bytes,
                shared: true,
                ..
            }) => bytes.shared_backing(),
            _ => None,
        };
        match (backing(left), backing(right)) {
            (Some(a), Some(b)) => a.shares_data_block(&b),
            _ => false,
        }
    }

    pub(super) fn array_buffer_getter_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
    ) -> Result<Value, JsError> {
        let Some(Cell::ArrayBuffer {
            bytes,
            shared,
            detached,
            max_byte_length,
            resizable,
            immutable,
            ..
        }) = self.core.heap.get(this)
        else {
            return Err(self.type_error(
                p,
                "ArrayBuffer accessor called on incompatible receiver".into(),
            ));
        };
        let length = bytes.len() as f64;
        let max_length = *max_byte_length as f64;
        let result =
            array_buffer_length_value(native, *shared, *detached, length, max_length, *resizable)
                .or_else(|| {
                    array_buffer_flag_value(native, *shared, *detached, *immutable, *resizable)
                });
        match result {
            Some(result) => Ok(result),
            None => Err(self.type_error(
                p,
                "ArrayBuffer accessor called on incompatible receiver".into(),
            )),
        }
    }

    pub(super) fn construct_buffer_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        args: &[Value],
        new_target: Value,
    ) -> Result<Value, JsError> {
        let shared = native == Native::SharedArrayBuffer;
        let length = self.array_buffer_to_index(
            p,
            args.first().copied().unwrap_or_else(|| Value::number(0.0)),
        )?;
        let options = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let max_byte_length_option = self.array_buffer_max_byte_length_option(p, options)?;
        let resizable = max_byte_length_option.is_some();
        let max_byte_length = max_byte_length_option.unwrap_or(length);
        if max_byte_length < length {
            return Err(self.range_error(p, "maxByteLength is less than byteLength".into()));
        }
        if resizable {
            self.reserve_resizable_array_buffer(p, max_byte_length)?;
        }
        let prototype = self.array_buffer_prototype_from_new_target(p, new_target, shared)?;
        let bytes = if shared {
            self.shared_array_buffer_bytes(p, length, max_byte_length, resizable)?
        } else {
            self.array_buffer_zeroed_bytes(p, length)?.into()
        };
        let buffer = self.core.heap.alloc(Cell::ArrayBuffer {
            object: Box::new(Self::empty_object(prototype)),
            bytes,
            shared,
            detached: false,
            max_byte_length,
            resizable,
            immutable: false,
        });
        self.intern_atom("byteLength");
        Ok(buffer)
    }

    /// The `maxByteLength` option of the ArrayBuffer constructor, `None` when it is absent
    /// (`options` not an object, or its `maxByteLength` undefined).
    fn array_buffer_max_byte_length_option(
        &mut self,
        p: &ResidualProgram,
        options: Value,
    ) -> Result<Option<usize>, JsError> {
        if options.is_undefined() || self.object_data(options).is_none() {
            return Ok(None);
        }
        let atom = self.intern_atom("maxByteLength");
        let value = self.get_property(p, options, atom)?;
        (!value.is_undefined())
            .then(|| self.array_buffer_to_index(p, value))
            .transpose()
    }

    /// Reserves the capacity of a resizable buffer up front, failing with a RangeError when it
    /// cannot be had.
    fn reserve_resizable_array_buffer(
        &mut self,
        p: &ResidualProgram,
        max_byte_length: usize,
    ) -> Result<(), JsError> {
        let mut reservation = Vec::<u8>::new();
        reservation
            .try_reserve_exact(max_byte_length)
            .map_err(|_| self.range_error(p, "ArrayBuffer maxByteLength is too large".into()))?;
        Ok(())
    }

    /// The storage of a new SharedArrayBuffer of `length` bytes that may grow to `max_byte_length`.
    fn shared_array_buffer_bytes(
        &mut self,
        p: &ResidualProgram,
        length: usize,
        max_byte_length: usize,
        resizable: bool,
    ) -> Result<crate::heap::BufferBytes, JsError> {
        Ok(crate::heap::BufferBytes::from_shared(
            crate::shared_backing::SharedBacking::new(length, max_byte_length, resizable)
                .map_err(|_| self.range_error(p, "SharedArrayBuffer allocation failed".into()))?,
        ))
    }

    fn array_buffer_prototype_from_new_target(
        &mut self,
        p: &ResidualProgram,
        new_target: Value,
        shared: bool,
    ) -> Result<Value, JsError> {
        self.prototype_from_new_target(p, new_target, |vm, _, realm| {
            let (native, fallback) = if shared {
                (
                    Native::SharedArrayBuffer,
                    vm.prototypes.shared_array_buffer_proto,
                )
            } else {
                (Native::ArrayBuffer, vm.prototypes.array_buffer_proto)
            };
            Ok(vm
                .realm
                .intrinsics
                .builtin_prototypes
                .get(&(realm, native))
                .copied()
                .unwrap_or(fallback))
        })
    }

    pub(super) fn array_buffer_zeroed_bytes(
        &mut self,
        p: &ResidualProgram,
        length: usize,
    ) -> Result<Vec<u8>, JsError> {
        zeroed_byte_vec(length)
            .ok_or_else(|| self.range_error(p, "ArrayBuffer length is too large".into()))
    }

    fn array_buffer_intrinsic_prototype(&self, shared: bool) -> Value {
        let native = if shared {
            Native::SharedArrayBuffer
        } else {
            Native::ArrayBuffer
        };
        self.core.realm.intrinsics.builtin_prototypes[&(self.core.realm.globals, native)]
    }

    pub(super) fn new_fixed_array_buffer(
        &mut self,
        p: &ResidualProgram,
        length: usize,
        shared: bool,
    ) -> Result<Value, JsError> {
        let bytes = if shared {
            crate::heap::BufferBytes::from_shared(
                crate::shared_backing::SharedBacking::new(length, length, false).map_err(|_| {
                    self.range_error(p, "SharedArrayBuffer allocation failed".into())
                })?,
            )
        } else {
            self.array_buffer_zeroed_bytes(p, length)?.into()
        };
        Ok(self.fixed_array_buffer_from(bytes, shared))
    }

    /// A fixed-length intrinsic ArrayBuffer that takes ownership of `bytes`.
    pub(super) fn fixed_array_buffer_from(
        &mut self,
        bytes: crate::heap::BufferBytes,
        shared: bool,
    ) -> Value {
        let prototype = self.array_buffer_intrinsic_prototype(shared);
        let length = bytes.len();
        self.core.heap.alloc(Cell::ArrayBuffer {
            object: Box::new(Self::empty_object(prototype)),
            bytes,
            shared,
            detached: false,
            max_byte_length: length,
            resizable: false,
            immutable: false,
        })
    }

    pub(super) fn array_buffer_to_index(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<usize, JsError> {
        self.buffer_to_index(p, value, BufferIndexUse::ArrayBufferLength)
    }

    pub(super) fn buffer_to_index(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        usage: BufferIndexUse,
    ) -> Result<usize, JsError> {
        let number = self.to_number(p, value)?;
        let Some(index) = crate::units::to_index(number) else {
            let message = match usage {
                BufferIndexUse::ArrayBufferLength => {
                    "ArrayBuffer length is out of range".to_owned()
                }
                BufferIndexUse::TypedArrayByteOffset => format!(
                    "Start offset {} is outside the bounds of the buffer",
                    crate::number_to_string::format(number),
                ),
            };
            return Err(self.range_error(p, message));
        };
        Ok(index)
    }
}

/// Zeroed bytes straight from the allocator (`calloc`/`mmap` for large sizes), so pages that are
/// never written stay unmapped instead of being touched by a fill.
pub(crate) fn zeroed_byte_vec(length: usize) -> Option<Vec<u8>> {
    if length == 0 {
        return Some(Vec::new());
    }
    let layout = std::alloc::Layout::array::<u8>(length).ok()?;
    // SAFETY: `layout` is non-zero-sized; a non-null result is `length` zeroed bytes allocated
    // with the global allocator and `u8` layout, exactly what `Vec<u8>` owns.
    unsafe {
        let ptr = std::alloc::alloc_zeroed(layout);
        (!ptr.is_null()).then(|| Vec::from_raw_parts(ptr, length, length))
    }
}

/// The value of a byte-length getter of an ArrayBuffer or SharedArrayBuffer (`byteLength`,
/// `maxByteLength`), `None` for any other native. `length` is the current byte length.
fn array_buffer_length_value(
    native: Native,
    shared: bool,
    detached: bool,
    length: f64,
    max_length: f64,
    resizable: bool,
) -> Option<Value> {
    Some(match native {
        Native::ArrayBufferByteLengthGetter if !shared => {
            Value::number(if detached { 0.0 } else { length })
        }
        Native::SharedArrayBufferByteLengthGetter if shared => Value::number(length),
        Native::ArrayBufferMaxByteLengthGetter if !shared => Value::number(if detached {
            0.0
        } else if resizable {
            max_length
        } else {
            length
        }),
        Native::SharedArrayBufferMaxByteLengthGetter if shared => {
            Value::number(if resizable { max_length } else { length })
        }
        _ => return None,
    })
}

/// The value of a flag getter of an ArrayBuffer or SharedArrayBuffer (`detached`, `immutable`,
/// `resizable`, `growable`), `None` for any other native.
fn array_buffer_flag_value(
    native: Native,
    shared: bool,
    detached: bool,
    immutable: bool,
    resizable: bool,
) -> Option<Value> {
    let flag = match native {
        Native::ArrayBufferDetachedGetter if !shared => detached,
        Native::ArrayBufferImmutableGetter if !shared => immutable,
        Native::ArrayBufferResizableGetter if !shared => resizable,
        Native::SharedArrayBufferGrowableGetter if shared => resizable && !detached,
        _ => return None,
    };
    Some(if flag { Value::TRUE } else { Value::FALSE })
}
