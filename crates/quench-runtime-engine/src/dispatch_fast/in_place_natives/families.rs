//! The in-place families of each native (`IN_PLACE_FAMILIES`): which family bodies can answer
//! it, read once per native from the catalog by `runs_no_guest_code` and `in_place_in_loop`.
#![allow(unused_imports)]
use super::*;

/// The in-place families, one bit each, in the order `in_place_family_value` tries them. A family's
/// row names the natives whose body its functions answer (`member_families`): each family's arms are
/// listed here beside its bit, and its answering body is `FAMILY_ANSWERS` in `in_place_natives`.
macro_rules! native_families {
    ($( $(#[$doc:meta])* $family:ident = $bit:literal : |$native:ident| $member:expr ;)*) => {
        $( $(#[$doc])* pub(super) const $family: u16 = 1 << $bit; )*

        /// The families whose membership holds for `native`.
        const fn member_families(native: Native) -> u16 {
            let mut families = 0;
            $( {
                let $native = native;
                if $member {
                    families |= $family;
                }
            } )*
            families
        }
    };
}

native_families! {
    /// The steady natives, which `Vm::steady_native_value` answers before the cascade.
    STEADY = 0 : |native| matches!(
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
            | Native::SetAdd
            | Native::MapDelete
            | Native::SetDelete
            | Native::ArrayIsArray
            | Native::JsonStringify
            | Native::DateNow
            | Native::BigIntAsIntN
            | Native::BigIntAsUintN
            | Native::BigInt
    );
    /// Math functions of Numbers (`math_value`).
    MATH = 1 : |native| native.is_math_function();
    /// `String.prototype` methods that run no guest code (`Vm::pure_string_method_call`).
    PURE_STRING = 2 : |native| native.is_pure_string_method();
    /// The OBJECT family: object queries whose steps observe nothing (`object_value`).
    OBJECT = 3 : |native| matches!(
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
    );
    /// The COLLECTION family: the natives `collection_value` has an arm for (`collections::collection_arm`).
    COLLECTION = 4 : |native| super::collections::collection_arm(native) != super::collections::NO_COLLECTION_ARM;
    /// The ARRAY family: a dense array's mutators and builders, and an array iterator's step.
    ARRAY = 5 : |native| matches!(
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
    );
    /// The INTERNAL_SLOT family: natives that read the receiver's own record or the realm's state.
    INTERNAL_SLOT = 6 : |native| matches!(
        native,
        Native::MapKeys
            | Native::MapValues
            | Native::MapEntries
            | Native::IteratorClose
            | Native::StringToString
            | Native::StringValueOf
            | Native::FunctionToString
            | Native::RegExpLegacyGetter
    );
    /// The PRIMITIVE family: conversions and predicates of primitives (`primitive_value`).
    PRIMITIVE = 7 : |native| matches!(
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
    );
    /// The PRIMITIVE_LEAF family: natives of `Vm::call_primitive_native` that, for a primitive receiver and
    /// arguments that are not objects, run no guest code, observe no frame and have no effect beyond allocating
    /// their result (`primitive_leaf_value`), and the `string_leaf` natives.
    PRIMITIVE_LEAF = 8 : |native| matches!(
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
    ) || string_leaf(native);
}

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
    member_families(native)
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
