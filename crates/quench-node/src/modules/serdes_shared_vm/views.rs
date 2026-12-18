//! lib/v8.js view classes on the wire: `write_view` and `read_view` and the bytes of a view.

use super::*;

/// A view class lib/v8.js serializes as a host object: its index on the wire, its element
/// size and its global constructor.
pub(crate) struct ViewType {
    brand: BuiltinBrand,
    index: u32,
    element_size: usize,
    constructor: &'static str,
}

/// lib/v8.js `arrayBufferViewTypes`; a Node Buffer travels under `BUFFER_INDEX`.
const VIEW_TYPES: [ViewType; 13] = [
    ViewType {
        brand: BuiltinBrand::Int8Array,
        index: 0,
        element_size: 1,
        constructor: "Int8Array",
    },
    ViewType {
        brand: BuiltinBrand::Uint8Array,
        index: 1,
        element_size: 1,
        constructor: "Uint8Array",
    },
    ViewType {
        brand: BuiltinBrand::Uint8ClampedArray,
        index: 2,
        element_size: 1,
        constructor: "Uint8ClampedArray",
    },
    ViewType {
        brand: BuiltinBrand::Int16Array,
        index: 3,
        element_size: 2,
        constructor: "Int16Array",
    },
    ViewType {
        brand: BuiltinBrand::Uint16Array,
        index: 4,
        element_size: 2,
        constructor: "Uint16Array",
    },
    ViewType {
        brand: BuiltinBrand::Int32Array,
        index: 5,
        element_size: 4,
        constructor: "Int32Array",
    },
    ViewType {
        brand: BuiltinBrand::Uint32Array,
        index: 6,
        element_size: 4,
        constructor: "Uint32Array",
    },
    ViewType {
        brand: BuiltinBrand::Float32Array,
        index: 7,
        element_size: 4,
        constructor: "Float32Array",
    },
    ViewType {
        brand: BuiltinBrand::Float64Array,
        index: 8,
        element_size: 8,
        constructor: "Float64Array",
    },
    ViewType {
        brand: BuiltinBrand::DataView,
        index: 9,
        element_size: 1,
        constructor: "DataView",
    },
    ViewType {
        brand: BuiltinBrand::BigInt64Array,
        index: 11,
        element_size: 8,
        constructor: "BigInt64Array",
    },
    ViewType {
        brand: BuiltinBrand::BigUint64Array,
        index: 12,
        element_size: 8,
        constructor: "BigUint64Array",
    },
    ViewType {
        brand: BuiltinBrand::Float16Array,
        index: 13,
        element_size: 2,
        constructor: "Float16Array",
    },
];
pub(crate) const BUFFER_INDEX: u32 = 10;
const BUFFER_ELEMENT_SIZE: usize = 1;

/// Write `view` as lib/v8.js's `_writeHostObject` does: its wire index, byte length and
/// bytes. `false`, writing nothing, when it is no view of a serializable class.
pub(crate) fn write_view(
    c: &mut Context<'_>,
    output: &WireOutput,
    view: RootId,
) -> Result<bool, RootedError> {
    let Some(storage) = c.buffer_storage_rooted(view)? else {
        return Ok(false);
    };
    let key = c.string_rooted("constructor");
    let constructor = c.get_property_rooted(view, key)?;
    let buffer = crate::modules::buffer_shared_vm::fast_buffer(c)?;
    let index = if c.same_value_rooted(constructor, buffer)? {
        BUFFER_INDEX
    } else {
        match VIEW_TYPES
            .iter()
            .find(|view_type| view_type.brand == storage.kind)
        {
            Some(view_type) => view_type.index,
            None => return Ok(false),
        }
    };
    let bytes = c.view_bytes_rooted(view).unwrap_or_default();
    quench_runtime::write_uint32(output, index);
    quench_runtime::write_uint32(output, bytes.len() as u32);
    quench_runtime::write_raw_bytes(output, &bytes);
    Ok(true)
}

/// Read a view `write_view` wrote, as lib/v8.js's `_readHostObject` does. The input's
/// bytes start at `base` in `buffer`: an aligned view shares them, a misaligned one gets
/// a copy. `None` for an unknown class index.
pub(crate) fn read_view(
    c: &mut Context<'_>,
    input: &SharedWireInput,
    buffer: RootId,
    base: usize,
) -> Result<Option<RootId>, RootedError> {
    let (index, byte_length) = {
        let mut input = input.borrow_mut();
        (input.read_uint32(), input.read_uint32())
    };
    let (Some(index), Some(byte_length)) = (index, byte_length) else {
        return Err(throw_error(c, DESERIALIZATION_ERROR));
    };
    let Some((element_size, constructor)) = view_class(c, index)? else {
        return Ok(None);
    };
    let byte_length = byte_length as usize;
    let Some(offset) = input.borrow_mut().read_raw(byte_length) else {
        return Err(throw_error(c, DESERIALIZATION_ERROR));
    };
    let (buffer, start) = aligned_view_buffer(c, buffer, base + offset, element_size, byte_length)?;
    let start = c.number(start as f64);
    let length = c.number((byte_length / element_size) as f64);
    c.construct_rooted(constructor, constructor, &[buffer, start, length])
        .map(Some)
}

/// The element size and global constructor of the view class `index` names; `None` for an
/// unknown index.
fn view_class(c: &mut Context<'_>, index: u32) -> Result<Option<(usize, RootId)>, RootedError> {
    if index == BUFFER_INDEX {
        let constructor = crate::modules::buffer_shared_vm::fast_buffer_constructor(c)?;
        return Ok(Some((BUFFER_ELEMENT_SIZE, constructor)));
    }
    let Some(view_type) = VIEW_TYPES.iter().find(|view_type| view_type.index == index) else {
        return Ok(None);
    };
    let constructor = c.with_startup_intrinsics(|c| {
        let global = c.global_root()?;
        c.get_named_property_rooted(global, view_type.constructor)
    })?;
    Ok(Some((view_type.element_size, constructor)))
}

/// The buffer and start a view over `start` reads from: the shared `buffer` when `start` is
/// aligned to the element size, otherwise a copy of the bytes from `start` on.
fn aligned_view_buffer(
    c: &mut Context<'_>,
    buffer: RootId,
    start: usize,
    element_size: usize,
    byte_length: usize,
) -> Result<(RootId, usize), RootedError> {
    if start.is_multiple_of(element_size) {
        return Ok((buffer, start));
    }
    let bytes = c
        .bytes_prefix_rooted(buffer, start + byte_length)
        .unwrap_or_default();
    let copy = c.uint8_array_rooted(&bytes[start.min(bytes.len())..])?;
    Ok((c.get_named_property_rooted(copy, quench_runtime::static_name!("buffer"))?, 0))
}

/// The bytes of an ArrayBuffer view; none for any other value.
pub(crate) fn view_bytes(
    c: &mut Context<'_>,
    value: RootId,
) -> Result<Option<Vec<u8>>, RootedError> {
    let storage = c.buffer_storage_rooted(value)?;
    let is_view = storage.is_some_and(|storage| {
        storage.kind != BuiltinBrand::ArrayBuffer && storage.kind != BuiltinBrand::SharedArrayBuffer
    });
    Ok(if is_view {
        c.view_bytes_rooted(value)
    } else {
        None
    })
}
