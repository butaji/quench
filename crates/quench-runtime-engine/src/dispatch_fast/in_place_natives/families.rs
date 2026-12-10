//! The in-place families of each native (`IN_PLACE_FAMILIES`): which family bodies can answer
//! it, read once per native from the catalog by `runs_no_guest_code` and `in_place_in_loop`.
#![allow(unused_imports)]
use super::*;

// The in-place families, one bit each, in the order `in_place_native_value` tries them.
pub(super) const STEADY: u16 = 1 << 0;
pub(super) const MATH: u16 = 1 << 1;
pub(super) const PURE_STRING: u16 = 1 << 2;
pub(super) const OBJECT: u16 = 1 << 3;
pub(super) const COLLECTION: u16 = 1 << 4;
pub(super) const ARRAY: u16 = 1 << 5;
pub(super) const INTERNAL_SLOT: u16 = 1 << 6;
pub(super) const PRIMITIVE: u16 = 1 << 7;
pub(super) const PRIMITIVE_LEAF: u16 = 1 << 8;
/// A native with an in-place row (`native_calls::in_place_row`): its row's body answers it alone.
pub(super) const ROW: u16 = 1 << 9;

/// The families whose functions below can answer `native`: each family's arms, listed
/// beside the function that holds them. A native outside every family completes through
/// the native itself, with no in-place attempt. A native with an in-place row is answered by
/// that row alone, so its family arms are not listed here.
const fn in_place_families(native: Native) -> u16 {
    if super::super::native_calls::in_place_row(native).is_some() {
        return ROW;
    }
    value_families(native) | element_families(native)
}

/// The families of `native` that read values, objects, math or pure strings (`Vm::steady_native_value`).
const fn value_families(native: Native) -> u16 {
    let mut families = steady_family(native) | object_family(native);
    if native.is_math_function() {
        families |= MATH;
    }
    if native.is_pure_string_method() {
        families |= PURE_STRING;
    }
    families
}

/// The steady natives, which `Vm::steady_native_value` answers before the cascade.
const fn steady_family(native: Native) -> u16 {
    if matches!(
        native,
        Native::ArrayPush
            | Native::ArrayPop
            | Native::StringCharCodeAt
            | Native::StringCharAt
            | Native::StringCodePointAt
            | Native::MapGet
            | Native::MapHas
            | Native::SetHas
            | Native::WeakMapGet
            | Native::WeakMapHas
            | Native::WeakSetHas
            | Native::MapSet
            | Native::ArrayIsArray
            | Native::JsonStringify
            | Native::DateNow
            | Native::BigIntAsIntN
            | Native::BigIntAsUintN
            | Native::BigInt
    ) {
        STEADY
    } else {
        0
    }
}

/// The OBJECT family: object queries whose steps observe nothing (`object_value`).
const fn object_family(native: Native) -> u16 {
    if matches!(
        native,
        Native::ObjectCreate
            | Native::ObjectPrototypeHasOwnProperty
            | Native::ObjectPrototypePropertyIsEnumerable
            | Native::ObjectHasOwn
            | Native::ObjectIs
            | Native::ReflectGet
            | Native::ReflectHas
            | Native::ObjectValues
            | Native::ObjectEntries
            | Native::ReflectGetPrototypeOf
            | Native::ObjectPrototypeToString
            | Native::SymbolFor
            | Native::ObjectGetPrototypeOf
    ) {
        OBJECT
    } else {
        0
    }
}

/// The families of `native` that work on collections, arrays, internal slots, primitives and
/// leaves of primitives.
const fn element_families(native: Native) -> u16 {
    collection_family(native)
        | array_family(native)
        | slot_family(native)
        | primitive_family(native)
        | leaf_family(native)
}

/// The COLLECTION family: Map and Set mutators, typed-array elements, DataView and Date reads.
const fn collection_family(native: Native) -> u16 {
    if matches!(
        native,
        Native::MapSet
            | Native::MapDelete
            | Native::MapClear
            | Native::SetAdd
            | Native::SetDelete
            | Native::SetClear
            | Native::ArrayBufferIsView
            | Native::TypedArrayAt
            | Native::Uint8ArrayIndexOf
            | Native::Uint8ArrayIncludes
            | Native::Uint8ArrayFill
    ) || quench_runtime::vm::data_view::data_view_element(native)
        || quench_runtime::vm::date::date_reads(native)
    {
        COLLECTION
    } else {
        0
    }
}

/// The ARRAY family: a dense array's mutators and builders, and an array iterator's step.
const fn array_family(native: Native) -> u16 {
    if matches!(
        native,
        Native::ArraySplice
            | Native::ArrayUnshift
            | Native::ArrayShift
            | Native::ArrayIteratorNext
            | Native::ArrayFrom
            | Native::ArrayOf
            | Native::ArrayLastIndexOf
            | Native::ArrayReverse
            | Native::ArrayToReversed
            | Native::ArrayWith
    ) {
        ARRAY
    } else {
        0
    }
}

/// The INTERNAL_SLOT family: natives that read the receiver's own record or the realm's state.
const fn slot_family(native: Native) -> u16 {
    if matches!(
        native,
        Native::MapKeys
            | Native::MapValues
            | Native::MapEntries
            | Native::IteratorClose
            | Native::StringToString
            | Native::StringValueOf
            | Native::FunctionToString
            | Native::RegExpLegacyGetter
    ) {
        INTERNAL_SLOT
    } else {
        0
    }
}

/// The PRIMITIVE family: conversions and predicates of primitives (`primitive_value`).
const fn primitive_family(native: Native) -> u16 {
    if matches!(
        native,
        Native::StringFromCharCode
            | Native::Boolean
            | Native::String
            | Native::Number
            | Native::NumberString
            | Native::StringLocaleCompare
            | Native::GlobalIsNaN
            | Native::GlobalIsFinite
            | Native::NumberIsNaN
            | Native::NumberIsFinite
            | Native::NumberIsInteger
            | Native::NumberIsSafeInteger
            | Native::NumberFixed
    ) {
        PRIMITIVE
    } else {
        0
    }
}

/// The PRIMITIVE_LEAF family: `primitive_leaf` and `string_leaf` natives.
const fn leaf_family(native: Native) -> u16 {
    if primitive_leaf(native) || string_leaf(native) {
        PRIMITIVE_LEAF
    } else {
        0
    }
}

/// Natives of `Vm::call_primitive_native` that, for a primitive receiver and arguments that
/// are not objects, run no guest code, observe no frame and have no effect beyond allocating
/// their result: their conversions of primitives run none.
const fn primitive_leaf(native: Native) -> bool {
    matches!(
        native,
        Native::ParseInt
            | Native::NumberParseFloat
            | Native::NumberString
            | Native::NumberValueOf
            | Native::BooleanToString
            | Native::BooleanValueOf
            | Native::BigIntValueOf
            | Native::StringFromCodePoint
            | Native::EncodeUri
            | Native::EncodeUriComponent
            | Native::DecodeUri
            | Native::DecodeUriComponent
            | Native::GlobalEscape
            | Native::GlobalUnescape
    )
}

/// `String.prototype` methods of `Vm::call_primitive_native` that, for a string receiver and
/// arguments that are not objects, run no guest code: `replace` and `replaceAll` look
/// `Symbol.replace` up only on an object pattern (ES2025), and a pattern that is not an object
/// makes no RegExp.
pub(super) const fn string_leaf(native: Native) -> bool {
    matches!(
        native,
        Native::StringReplace
            | Native::StringReplaceAll
            | Native::StringNormalize
            | Native::StringIsWellFormed
            | Native::StringToWellFormed
    )
}

/// The catalog fact the lean native rows derive from (`native_calls::in_place_handler`): whether
/// `native` has an in-place body, which runs no guest code, raises nothing and observes no frame.
pub(crate) const fn runs_no_guest_code(native: Native) -> bool {
    IN_PLACE_FAMILIES[native as usize] != 0
}

/// Whether a compiled loop may call `native` in place, through its in-place body, and go on
/// (`lane_region::native_calls::Inline::InPlace`): the body runs no guest code, raises nothing
/// and observes no frame (`runs_no_guest_code`), and changes no array's elements, which a loop's
/// hoisted views and folded facts do not survive.
pub(crate) const fn in_place_in_loop(native: Native) -> bool {
    let families = IN_PLACE_FAMILIES[native as usize];
    families != 0
        && families & ARRAY == 0
        && !matches!(
            native,
            Native::ArrayPush | Native::ArrayPop | Native::Uint8ArrayFill
        )
}

/// `in_place_families` of every native, by discriminant.
pub(super) const IN_PLACE_FAMILIES: [u16; Native::COUNT as usize] = {
    let mut table = [0; Native::COUNT as usize];
    let mut index = 0;
    while index < Native::COUNT {
        table[index as usize] = in_place_families(Native::from_discriminant(index).unwrap());
        index += 1;
    }
    table
};
