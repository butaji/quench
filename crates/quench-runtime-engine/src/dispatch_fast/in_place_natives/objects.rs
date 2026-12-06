//! Object, Reflect and Symbol natives of in-place calls: the queries whose steps observe nothing
//! (`object_value`), and the `Object.prototype.toString` brand (`object_to_string_in_place`).
#![allow(unused_imports)]
use super::*;
use quench_runtime::vm::object_get::ordinary_chain::ChainRead;

/// Object queries whose steps observe nothing: `Object.create` without properties, an own
/// property query by a string key (`Vm::plain_own_property_query`), `Object.is`, and `super`
/// reads (`Reflect.get` and `Reflect.has`, see `reflect_value`). `object_listing_value` takes
/// the rest. `Object.keys` and `Object.assign` are rows (`native_calls`).
pub(super) fn object_value(
    vm: &mut Vm,
    code: &ResidualProgram,
    native: Native,
    receiver: Value,
    args: &[Value],
) -> Option<Value> {
    let argument = args.first().copied().unwrap_or(Value::UNDEFINED);
    match native {
        Native::ObjectCreate
            if args
                .get(1)
                .is_none_or(|properties| properties.is_undefined()) =>
        {
            vm.object_create(argument)
        }
        Native::ObjectPrototypeHasOwnProperty | Native::ObjectPrototypePropertyIsEnumerable => {
            vm.plain_own_property_query(code, native, receiver, *args.first()?)
        }
        Native::ObjectHasOwn => vm.plain_own_property_query(
            code,
            Native::ObjectPrototypeHasOwnProperty,
            *args.first()?,
            *args.get(1)?,
        ),
        // Pure of any arguments: SameValue.
        Native::ObjectIs => vm.call_object_native(code, Native::ObjectIs, args).ok(),
        Native::ReflectGet | Native::ReflectHas => reflect_value(vm, native, args),
        _ => object_listing_value(vm, code, native, receiver, argument, args),
    }
}

/// The rest of `object_value`: an object's own enumerable properties its shape lists, the
/// prototype reads of an ordinary object, `Object.prototype.toString` and `Symbol.for` of a string.
fn object_listing_value(
    vm: &mut Vm,
    code: &ResidualProgram,
    native: Native,
    receiver: Value,
    argument: Value,
    args: &[Value],
) -> Option<Value> {
    match native {
        _ if let Some(kind) =
            quench_runtime::vm::object_keys::EnumerableOwnPropertyKind::of(native) =>
        {
            let listed = vm.plain_enumerable_own_properties(argument, kind);
            vm.fast_declined(native, listed)
        }
        Native::ReflectGetPrototypeOf => {
            Some(vm.heap_reads().ordinary_object(*args.first()?)?.proto())
        }
        Native::ObjectGetPrototypeOf => {
            let prototype = vm.plain_object_get_prototype_of(args);
            vm.fast_declined(native, prototype)
        }
        Native::ObjectPrototypeToString => object_to_string_in_place(vm, code, receiver),
        // The registry lookup of a string key, which ToString leaves as it is.
        Native::SymbolFor
            if args
                .first()
                .is_some_and(|key| vm.heap_reads().is_string(*key)) =>
        {
            vm.call_symbol_native(code, Native::SymbolFor, args).ok()
        }
        _ => None,
    }
}

/// `Reflect.get` and `Reflect.has` of a target whose chain shapes decide the answer
/// (`Vm::reflect_chain_read`); a symbol or index key of an ordinary target reads as a plain
/// keyed read. An accessor is a present property, whose getter only `get` calls.
fn reflect_value(vm: &mut Vm, native: Native, args: &[Value]) -> Option<Value> {
    let (target, key) = (*args.first()?, *args.get(1)?);
    if native == Native::ReflectGet && !vm.heap_reads().is_string(key) {
        vm.heap_reads().ordinary_object(target)?;
        return vm.plain_keyed_get(target, key);
    }
    match (native, vm.reflect_chain_read(target, key)?) {
        (_, ChainRead::Exotic(_)) | (Native::ReflectGet, ChainRead::Getter(_)) => None,
        (Native::ReflectGet, ChainRead::Value(value)) => Some(value),
        (Native::ReflectGet, _) => Some(Value::UNDEFINED),
        (_, ChainRead::Absent) => Some(Value::FALSE),
        _ => Some(Value::TRUE),
    }
}

/// `Object.prototype.toString` of `undefined`, `null`, or an object whose `@@toStringTag`
/// a plain lookup reads (`Vm::plain_keyed_get`, which declines accessors on the chain): its
/// brand and its tag then run no guest code. A proxy, whose brand asks `IsArray` of its
/// target, and a primitive, which the tag reads through its wrapper, take the native.
fn object_to_string_in_place(
    vm: &mut Vm,
    code: &ResidualProgram,
    receiver: Value,
) -> Option<Value> {
    if receiver.is_heap() {
        if matches!(vm.heap_reads().get(receiver), Some(Cell::Proxy { .. }))
            || !vm.is_object_like(receiver)
        {
            return None;
        }
        let tag = vm
            .well_known_symbols
            .get(quench_runtime::vm::WellKnownSymbol::ToStringTag)?;
        vm.plain_keyed_get(receiver, tag)?;
    } else if !receiver.is_undefined() && !receiver.is_null() {
        return None;
    }
    vm.object_prototype_to_string(code, receiver).ok()
}
