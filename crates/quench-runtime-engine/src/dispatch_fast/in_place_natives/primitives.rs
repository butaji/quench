//! Primitive natives of in-place calls: the conversions and predicates whose steps read no cell
//! but a string's text (`primitive_value`), and the default collation of `localeCompare`.
#![allow(unused_imports)]
use super::*;

/// Conversions and predicates of primitives whose steps read no cell but a string's text:
/// `String.fromCharCode` of numbers, `Boolean`, `String` of a string or an immediate
/// primitive, `Number` of a primitive, decimal `Number.prototype.toString`, the global
/// `isNaN` and `isFinite`, the `Number` predicates (`number::number_predicate`), and a
/// default-collation `localeCompare` of two strings (`default_locale_compare`).
pub(super) fn primitive_value(
    vm: &mut Vm,
    native: Native,
    receiver: Value,
    args: &[Value],
) -> Option<Value> {
    let argument = args.first().copied().unwrap_or(Value::UNDEFINED);
    match native {
        Native::StringFromCharCode => vm.from_char_code_numbers(args),
        Native::Boolean => Some(Value::boolean(vm.truthy(argument))),
        Native::String | Native::Number | Native::NumberString | Native::NumberFixed => {
            conversion_value(vm, native, receiver, args, argument)
        }
        Native::StringLocaleCompare => default_locale_compare(vm, receiver, args),
        Native::GlobalIsNaN | Native::GlobalIsFinite => {
            quench_runtime::vm::number::global_number_predicate(
                native,
                vm.primitive_to_number(argument)?,
            )
            .map(Value::boolean)
        }
        _ => quench_runtime::vm::number::number_predicate(native, argument).map(Value::boolean),
    }
}

/// The conversions `primitive_value` routes here. A call none of whose arms applies (such as
/// `Number()` without an argument) makes no conversion, and is no predicate either.
fn conversion_value(
    vm: &mut Vm,
    native: Native,
    receiver: Value,
    args: &[Value],
    argument: Value,
) -> Option<Value> {
    match native {
        Native::String => string_conversion(vm, argument, args),
        Native::Number if !args.is_empty() => vm.primitive_to_number(argument).map(Value::number),
        Native::NumberString => number_text(vm, receiver, args),
        Native::NumberFixed => vm.plain_number_to_fixed(receiver, args),
        _ => None,
    }
}

/// `String(value)`: a string itself, a number's decimal text, or an immediate's text. Without an
/// argument it makes no conversion.
fn string_conversion(vm: &mut Vm, argument: Value, args: &[Value]) -> Option<Value> {
    if vm.heap_reads().string(argument).is_some() {
        return Some(argument);
    }
    if let Some(number) = argument.as_number() {
        return Some(decimal_text(vm, number));
    }
    if args.is_empty() {
        return None;
    }
    Some(vm.allocate_string(quench_runtime::vm::coercion::immediate_to_string(argument)?))
}

/// `Number.prototype.toString` of a number: its decimal text without a radix (or radix 10),
/// else the general radix conversion.
fn number_text(vm: &mut Vm, receiver: Value, args: &[Value]) -> Option<Value> {
    if args
        .first()
        .is_none_or(|radix| radix.is_undefined() || radix.as_number() == Some(DECIMAL))
    {
        return Some(decimal_text(vm, receiver.as_number()?));
    }
    vm.plain_number_to_string(receiver, args)
}

/// `String.prototype.localeCompare` of two strings under the default collation, once a call
/// without locales or options has made it (`Vm::locale_compare_collation`): neither string
/// converts and no guest code runs.
fn default_locale_compare(vm: &Vm, receiver: Value, args: &[Value]) -> Option<Value> {
    // Its locales and options, the only arguments it reads past the other string, are absent.
    let [other, settings @ ..] = args else {
        return None;
    };
    let (locales, options) = (settings.first(), settings.get(1));
    if locales.is_some_and(|value| !value.is_undefined())
        || options.is_some_and(|value| !value.is_undefined())
    {
        return None;
    }
    let collation = vm.object_tables.default_collation.as_ref()?;
    let (left, right) = (
        vm.heap_reads().string(receiver)?,
        vm.heap_reads().string(*other)?,
    );
    Some(Value::number(
        collation.compare(left.host_string(), right.host_string()),
    ))
}

/// The radix `Number.prototype.toString` writes in place.
const DECIMAL: f64 = 10.0;

/// The decimal string of `number` (`Number::toString`, radix 10). A one-digit integer (-0
/// included) is the unit string of its digit, read from the heap's unit-string cache with no
/// number text built; any other number is formatted.
fn decimal_text(vm: &mut Vm, number: f64) -> Value {
    if (0.0..DECIMAL).contains(&number) && number.fract() == 0.0 {
        let digit = [b'0' + number as u8];
        return vm.allocate_unit_run(quench_runtime::vm::wtf16::Units::Ascii(&digit[..]));
    }
    vm.allocate_string(quench_runtime::vm::wtf16::JsString::from_number(number))
}
