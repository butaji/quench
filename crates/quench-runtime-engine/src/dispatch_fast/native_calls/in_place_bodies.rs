//! The in-place bodies of the natives whose rows call them directly (`in_place_row_value`): the array
//! and object rows, and the string rows, which fold to `pure_string_method_call`.
use super::*;

/// The in-place body of an `in_place_rows` native, called directly with its receiver and
/// arguments. Each arm is the body `Vm::in_place_native_value` reaches for that native, with
/// the same arguments and the same preconditions. `None` leaves the call to the native.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn in_place_row_value(
    vm: &mut Vm,
    code: &ResidualProgram,
    native: Native,
    receiver: Value,
    args: &[Value],
) -> Option<Value> {
    // A new attempt clears any flag a previous attempt left for its general native.
    vm.call.declined_fast = None;
    match native {
        // Each string row's body, folded to it by `pure_string_method_call`'s inlining.
        Native::StringSplit => {
            let parts = vm.pure_string_method_call(code, native, receiver, args);
            vm.fast_declined(native, parts)
        }
        Native::StringTrim
        | Native::StringIndexOf
        | Native::StringSlice
        | Native::StringToUpperCase
        | Native::StringToLowerCase
        | Native::StringPadStart
        | Native::StringStartsWith
        | Native::StringIncludes => vm.pure_string_method_call(code, native, receiver, args),
        _ => collection_row_value(vm, native, receiver, args),
    }
}

/// The in-place bodies of the array and object rows (`in_place_row_value`).
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn collection_row_value(
    vm: &mut Vm,
    native: Native,
    receiver: Value,
    args: &[Value],
) -> Option<Value> {
    match native {
        Native::ArrayAt => vm
            .prove_dense(receiver)
            .and_then(|proof| vm.plain_array_at(proof, args)),
        _ => collection_row_fallback(vm, native, receiver, args),
    }
}

/// The collection rows that are not the dense array hit: each its own copy or search, or declined.
#[cold]
#[inline(never)]
fn collection_row_fallback(
    vm: &mut Vm,
    native: Native,
    receiver: Value,
    args: &[Value],
) -> Option<Value> {
    match native {
        Native::ObjectKeys | Native::ObjectAssign => object_row_fallback(vm, native, args),
        _ => array_row_fallback(vm, native, receiver, args),
    }
}

/// The array rows of `collection_row_fallback`: a copy, a join, a fill, or a search of the receiver.
fn array_row_fallback(vm: &mut Vm, native: Native, receiver: Value, args: &[Value]) -> Option<Value> {
    match native {
        Native::ArraySlice => {
            let sliced = vm
                .prove_dense(receiver)
                .and_then(|proof| vm.plain_array_slice(proof, args));
            vm.fast_declined(native, sliced)
        }
        Native::ArrayConcat => {
            let joined = vm.array_concat_dense(receiver, args);
            vm.fast_declined(native, joined)
        }
        Native::ArrayIndexOf | Native::ArrayIncludes => {
            let found = vm.dense_search_resume(native, receiver, args);
            vm.fast_search_declined(native, found)
        }
        Native::ArrayJoin => vm
            .prove_dense(receiver)
            .and_then(|proof| vm.plain_array_join(proof, args)),
        Native::ArrayFill => vm.plain_array_fill(receiver, args),
        _ => None,
    }
}

/// The object rows of `collection_row_fallback`: the own enumerable keys, and a copy of the sources.
fn object_row_fallback(vm: &mut Vm, native: Native, args: &[Value]) -> Option<Value> {
    match native {
        Native::ObjectKeys => {
            let first = args.first().copied().unwrap_or(Value::UNDEFINED);
            let listed = vm.plain_enumerable_own_properties(
                first,
                quench_runtime::vm::object_keys::EnumerableOwnPropertyKind::Key,
            );
            vm.fast_declined(native, listed)
        }
        Native::ObjectAssign => {
            let copied = vm.plain_object_assign(args);
            vm.fast_declined(native, copied)
        }
        _ => None,
    }
}
