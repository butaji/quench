//! The builtins of the global object a residual image calls. Each is a row of the runtime's native rows
//! (`native_rows::holder_native`), and the residual answers a call from the argument kinds alone, at compile time.
//! A call the kinds do not prove declines the compile: the residual has no fallback to the engine's conversion.

use super::kinds::Val;
use quench_runtime::HostIntrinsic;
use quench_runtime::staged::call_native::MathCall;
use quench_runtime::tier_surface::Native;
use quench_runtime::typed_ir::IntRange;
use quench_runtime::vm::native_rows::{Holder, holder_native};
use quench_runtime::vm::number;
use quench_runtime::vm::string_extra::parse_integer;

/// The builtins of the global object the residual answers: `parseInt`.
const GLOBAL_BUILTINS: [Native; 1] = [Native::ParseInt];

/// The statics of the `Date` constructor the residual answers: `Date.now`, the clock edge's time value.
const DATE_STATICS: [Native; 1] = [Native::DateNow];

/// The methods of `Date.prototype` the residual answers: those that read a Date's time value, which it holds whole.
const DATE_METHODS: [Native; 2] = [Native::DateGetTime, Native::DateValueOf];

/// The radix `parseInt` reads when it is absent: 0, which takes the radix from the text.
const RADIX_ABSENT: i32 = 0;

/// The most arguments a `Math.min` or `Math.max` row takes (`MathCall::Extreme`); a missing one is the identity.
const MAX_EXTREME_ARGUMENTS: usize = 2;
/// The operands of `Math.imul`, which takes two.
const IMUL_ARGUMENTS: usize = 2;

/// The radix of the decimal digits, in which an integer's ToString reads back as itself.
const DECIMAL_RADIX: i64 = 10;

/// The value a global name reads when it names one of `GLOBAL_BUILTINS`.
pub(super) fn global(name: &str) -> Option<Val> {
    let native = holder_native(Holder::GlobalObject, name)?;
    GLOBAL_BUILTINS
        .contains(&native)
        .then_some(Val::Builtin(native))
}

/// The value `Date.name` reads when it names one of `DATE_STATICS` (no program writes the intrinsic).
pub(super) fn date_static(name: &str) -> Option<Val> {
    holder_native(Holder::DateConstructor, name)
        .filter(|native| DATE_STATICS.contains(native))
        .map(Val::Builtin)
}

/// The value `date.name` reads when it names one of `DATE_METHODS` (no program writes the intrinsic prototype).
pub(super) fn date_method(name: &str) -> Option<Val> {
    holder_native(Holder::DatePrototype, name)
        .filter(|native| DATE_METHODS.contains(native))
        .map(Val::Builtin)
}

/// The value the Lua global `global` holds, where the residual holds it: the language version, a string constant the
/// realm installs (`stdlib::VERSION`), or a host function (`lua_function`).
pub(super) fn lua_value(global: &str) -> Option<Val> {
    if global == quench_lua::stdlib::VERSION_NAME {
        return Some(Val::Text(quench_lua::stdlib::VERSION.into()));
    }
    lua_function(global)
}

/// The host function of the Lua realm a global binds, where the residual answers its call (`host_call`): the return
/// row (`HostIntrinsic::ReturnMulti`), `assert` (`ReturnMultiIfFirstHolds`), `tonumber`, `print`, `error`, `load`
/// and `setmetatable` (`metatables::call`).
pub(super) fn lua_function(global: &str) -> Option<Val> {
    quench_lua::stdlib::global_function(global)
        .filter(|function| {
            ANSWERED.contains(function)
                || super::metatables::sets_metatable(function.0)
                || matches!(
                    quench_lua::stdlib::function_intrinsic(*function),
                    Some(HostIntrinsic::ReturnMulti | HostIntrinsic::ReturnMultiIfFirstHolds)
                )
        })
        .map(|function| Val::HostFunction(function.0))
}

/// The Lua host functions whose calls the residual answers besides a return (`host_call`).
const ANSWERED: [quench_runtime::HostFunctionId; 4] = [
    quench_lua::stdlib::TONUMBER_ID,
    quench_lua::stdlib::PRINT_ID,
    quench_lua::stdlib::ERROR_ID,
    quench_lua::stdlib::LOAD_ID,
];

/// The answer of Lua host function `function` called with `arguments`, each the value of its one argument or
/// `undefined` (`Emitter::called_host`), or a decline:
/// - a return (`HostIntrinsic::ReturnMulti`) answers the primary value `Vm::set_return_values` answers. The count it
///   leaves in the multi-return channel only the rows that take extra returns read, and the residual declines those,
///   so a return of at most one value is a plain return; a return of more declines.
/// - `assert(value)` answers the value where its kind proves it truthy (`assert_of`).
/// - `print` writes its line (`print`).
/// - `error` raises (`raised`).
/// - `tonumber` of a number is that number, of `nil` is `nil` (`base::host_tonumber`). Of a run-time string it
///   declines (`TONUMBER_OF_TEXT`).
/// - `load` of a literal text is the chunk `program` compiled for it (`load`).
pub(super) fn host_call(
    program: &quench_runtime::ResidualProgram,
    function: u32,
    arguments: &[Val],
) -> Result<Val, String> {
    let function = quench_runtime::HostFunctionId(function);
    if function == quench_lua::stdlib::TONUMBER_ID {
        return to_number(arguments);
    }
    if function == quench_lua::stdlib::LOAD_ID {
        return load(program, arguments);
    }
    if function == quench_lua::stdlib::PRINT_ID {
        return print(arguments);
    }
    if function == quench_lua::stdlib::ERROR_ID {
        return raised(arguments);
    }
    match (quench_lua::stdlib::function_intrinsic(function), arguments) {
        (Some(HostIntrinsic::ReturnMulti), []) => Ok(Val::Undefined),
        (Some(HostIntrinsic::ReturnMulti), [value]) => Ok(*value),
        (Some(HostIntrinsic::ReturnMultiIfFirstHolds), [value]) => assert_of(value),
        (_, arguments) => Err(format!("a return of {} values", arguments.len())),
    }
}

/// Why `tonumber` of a run-time string (an argument) declines. Its answer is an integer (any int64), a float or `nil`
/// by the text, which a check at the call proves once. One representation serves every use only where it is exact for
/// each: a binary64 is for a `for` loop's bound, never for `..` or `print`, which write an integer and a float
/// differently, and no kind holds an int64 past int32. Splitting the program on the subtype needs the engine's
/// fallback for the subtypes the residual leaves, which an image links none of (`kinds::Host::Image`).
const TONUMBER_OF_TEXT: &str =
    "tonumber of a run-time string: its subtype (int64, float or nil) is the text's, no one representation is exact \
     for its uses (`..` writes an integer and a float apart), and an image has no fallback to split on it";

/// `print` of at most one value whose text the residual writes (`ops::lua_text`, or a boolean's), as `console.log`
/// writes its line (`Emitter::log_call`): the two differ only in the separator between values. It answers `nil`.
fn print(arguments: &[Val]) -> Result<Val, String> {
    match arguments {
        [] | [Val::Unset | Val::Bool(_) | Val::Boolean] => Ok(Val::Undefined),
        [value] if super::ops::lua_text(value) => Ok(Val::Undefined),
        arguments => Err(format!("print of {arguments:?}")),
    }
}

/// `error` of one message whose text the residual writes (`ops::lua_text`): the call raises it at level 1
/// (`Emitter::lua_error`) and never returns (`Val::Raised`). A level, or a value that is no text, declines.
fn raised(arguments: &[Val]) -> Result<Val, String> {
    match arguments {
        [message] if super::ops::lua_text(message) => Ok(Val::Raised),
        arguments => Err(format!("error of {arguments:?}")),
    }
}

/// `assert(value)` of one value: the value itself, where its kind proves it truthy (`Val::always_truthy`). A kind that
/// may be falsy declines: the residual cannot raise `assertion failed!` where it would be needed.
fn assert_of(value: &Val) -> Result<Val, String> {
    match value {
        Val::Unset => Ok(Val::Unset),
        value if value.always_truthy() => Ok(*value),
        other => Err(format!("assert of {other:?}, whose truthiness no kind proves")),
    }
}

/// `load(text)` of a text the build holds: the closure of the function the front-end compiled from it
/// (`quench_lua::compiler::literal_chunk`), as runtime `load` compiles it with `_ENV` the realm's global table. A
/// closure of no parent holds no word, and the closures each call makes differ only in identity, which no row reads.
/// A text with no such function (one that does not compile, where `load` answers `nil` and the message) declines.
fn load(program: &quench_runtime::ResidualProgram, arguments: &[Val]) -> Result<Val, String> {
    match arguments {
        [Val::Unset] => Ok(Val::Unset),
        [Val::Text(text)] => quench_lua::compiler::literal_chunk(program, &text.get())
            .map(Val::Closure)
            .ok_or_else(|| format!("load of {:?}, no chunk of the program", text.get())),
        arguments => Err(format!("load of {arguments:?}")),
    }
}

/// `tonumber` of one value whose subtype the kind holds (`host_call`).
fn to_number(arguments: &[Val]) -> Result<Val, String> {
    match arguments {
        [Val::Unset] => Ok(Val::Unset),
        [Val::Undefined | Val::Null] => Ok(Val::Undefined),
        [value] if value.rank().is_some() => Ok(*value),
        [Val::Argument] => Err(TONUMBER_OF_TEXT.into()),
        arguments => Err(format!("tonumber of {arguments:?}")),
    }
}

/// The row of a Math function the staged rows lower without an edge (`MathCall::Unary`, `MathCall::Extreme`,
/// `MathCall::Imul`), which `closed_math::math_row` emits over the Emit stage.
pub(super) fn math_row(native: Native) -> Option<MathCall> {
    number::math_call(native).filter(|call| {
        matches!(
            call,
            MathCall::Unary(_) | MathCall::Extreme(_) | MathCall::Imul
        )
    })
}

/// The answer of builtin `native` called with `arguments`, by their kinds; a call the kinds do not prove declines.
pub(super) fn call(native: Native, receiver: &Val, arguments: &[Val]) -> Result<Val, String> {
    match (native, math_row(native)) {
        (Native::ParseInt, _) => parse_int(arguments),
        // `Date.now()` and a Date's time value: a Number whatever the arguments, which none of them reads.
        (Native::DateNow, _) => Ok(Val::Number),
        (_, _) if DATE_METHODS.contains(&native) => match receiver {
            Val::Date => Ok(Val::Number),
            Val::Unset => Ok(Val::Unset),
            other => Err(format!("a Date method of {other:?}")),
        },
        (_, Some(call)) => math(call, arguments),
        (other, None) => Err(format!("a call of the builtin {other:?}")),
    }
}

/// A Math row's call: its operands are Numbers (an Int's Number, widened where it is emitted), of the count the row
/// takes; its kind is the one the row defines on them (`ops::rows::math`).
fn math(call: MathCall, arguments: &[Val]) -> Result<Val, String> {
    let count = match call {
        MathCall::Unary(_) => 1..=1,
        // Two operands: a missing one is `undefined`, whose ToInt32 is 0, which the residual does not emit.
        MathCall::Imul => IMUL_ARGUMENTS..=IMUL_ARGUMENTS,
        _ => 1..=MAX_EXTREME_ARGUMENTS,
    };
    if !count.contains(&arguments.len()) {
        return Err(format!("a Math row of {} arguments", arguments.len()));
    }
    // An operand no round has solved yet: the call's result follows in a later round (as `ops::binary`'s).
    if arguments.contains(&Val::Unset) {
        return Ok(Val::Unset);
    }
    for argument in arguments {
        match argument {
            Val::Number
            | Val::Real(..)
            | Val::Integer(_)
            | Val::Int(_)
            | Val::NumberOptional(false) => {}
            other => return Err(format!("a Math row of {other:?}")),
        }
    }
    super::ops::rows::math(call, arguments)
        .ok_or_else(|| format!("a Math row {call:?} of {arguments:?}"))
}

/// `parseInt(value)`, or `parseInt(value, radix)` of a radix the build holds. An integer answers its own value in the
/// decimal radix: its ToString reads back as itself, and an int32 is never negative zero. A Static text answers the
/// int32 the engine's conversion reads from it in the radix, folded here; a text that is no int32 (NaN, -0, out of
/// range) declines.
fn parse_int(arguments: &[Val]) -> Result<Val, String> {
    let (text, radix) = match arguments {
        [text] => (text, RADIX_ABSENT),
        [text, Val::Int(radix)] if radix.min == radix.max => (text, radix.min as i32),
        _ => return Err(format!("parseInt with arguments {arguments:?}")),
    };
    let decimal = radix == RADIX_ABSENT || i64::from(radix) == DECIMAL_RADIX;
    match text {
        Val::Int(range) if fits_int32(range) && decimal => Ok(Val::Int(*range)),
        Val::Text(text) => int32_of_text(&text.get(), radix),
        other => Err(format!("parseInt of {other:?}")),
    }
}

/// Whether every integer of `range` is an int32.
fn fits_int32(range: &IntRange) -> bool {
    range.min >= i64::from(i32::MIN) && range.max <= i64::from(i32::MAX)
}

/// The int32 `parseInt(text, radix)` answers, when it is one (`-0` and NaN and out-of-range values decline).
fn int32_of_text(text: &str, radix: i32) -> Result<Val, String> {
    let value = parse_integer(text, radix);
    let int = value as i32;
    let negative_zero = value == 0.0 && value.is_sign_negative();
    if f64::from(int) == value && !negative_zero {
        Ok(Val::Int(IntRange::singleton(int)))
    } else {
        Err(format!("parseInt of {text:?} is {value}, no int32"))
    }
}
