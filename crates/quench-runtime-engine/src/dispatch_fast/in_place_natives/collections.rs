//! Collection natives of in-place calls: the arms of collection_value and their table (in_place_natives.rs).
#![allow(unused_imports)]
use super::*;

/// Steps of collections and built-in records on their own receivers: the Map and Set
/// mutators (`Vm::plain_collection_mutation`, a dense `Map#set` first), a DataView element
/// get or set that raises nothing, a Date getter of a Date, and `ArrayBuffer.isView`.
pub(super) fn collection_value(
    vm: &mut Vm,
    code: &ResidualProgram,
    native: Native,
    receiver: Value,
    args: &[Value],
) -> Option<Value> {
    match COLLECTION_ARMS[native as usize] {
        MAP_SET_ARM if vm.map_set(receiver, args) => Some(receiver),
        MAP_SET_ARM | MUTATION_ARM => vm.plain_collection_mutation(code, native, receiver, args),
        ARRAY_BUFFER_IS_VIEW_ARM => Some(Value::boolean(
            vm.is_array_buffer_view(args.first().copied().unwrap_or(Value::UNDEFINED)),
        )),
        DATA_VIEW_ARM => vm.plain_data_view_access(native, receiver, args),
        DATE_ARM => vm.plain_date_get(native, receiver),
        TYPED_AT_ARM => vm.plain_typed_at(native, receiver, args),
        TYPED_INDEX_OF_ARM => vm.plain_typed_index_of(native, receiver, args),
        TYPED_INCLUDES_ARM => vm.plain_typed_includes(native, receiver, args),
        TYPED_FILL_ARM => vm.plain_typed_fill(native, receiver, args),
        _ => None,
    }
}

// The arms of `collection_value`, one code each, in `COLLECTION_ARMS`.
pub(super) const NO_COLLECTION_ARM: u8 = 0;
/// `Map.prototype.set`: its dense step first, then the general mutation.
const MAP_SET_ARM: u8 = 1;
/// The Map and Set mutators other than `set` (`plain_collection_mutation`).
const MUTATION_ARM: u8 = 2;
const ARRAY_BUFFER_IS_VIEW_ARM: u8 = 3;
const DATA_VIEW_ARM: u8 = 4;
const DATE_ARM: u8 = 5;
const TYPED_AT_ARM: u8 = 6;
const TYPED_INDEX_OF_ARM: u8 = 7;
const TYPED_INCLUDES_ARM: u8 = 8;
const TYPED_FILL_ARM: u8 = 9;

/// The `collection_value` arm of `native`, or `NO_COLLECTION_ARM`.
pub(super) const fn collection_arm(native: Native) -> u8 {
    if matches!(native, Native::MapSet) {
        MAP_SET_ARM
    } else if matches!(
        native,
        Native::MapDelete
            | Native::MapClear
            | Native::SetAdd
            | Native::SetDelete
            | Native::SetClear
    ) {
        MUTATION_ARM
    } else if matches!(native, Native::ArrayBufferIsView) {
        ARRAY_BUFFER_IS_VIEW_ARM
    } else if quench_runtime::vm::data_view::data_view_element_of(native).is_some() {
        DATA_VIEW_ARM
    } else if quench_runtime::vm::date::date_reads(native) {
        DATE_ARM
    } else if matches!(native, Native::TypedArrayAt) {
        TYPED_AT_ARM
    } else if matches!(native, Native::Uint8ArrayIndexOf) {
        TYPED_INDEX_OF_ARM
    } else if matches!(native, Native::Uint8ArrayIncludes) {
        TYPED_INCLUDES_ARM
    } else if matches!(native, Native::Uint8ArrayFill) {
        TYPED_FILL_ARM
    } else {
        NO_COLLECTION_ARM
    }
}

/// `collection_arm` of every native, by discriminant: one table read selects the arm.
const COLLECTION_ARMS: [u8; Native::COUNT as usize] = {
    let mut table = [NO_COLLECTION_ARM; Native::COUNT as usize];
    let mut index = 0;
    while index < Native::COUNT {
        table[index as usize] = collection_arm(Native::from_discriminant(index).unwrap());
        index += 1;
    }
    table
};
