//! Builtin and Math intrinsics, and the Number methods the kinds name.
use super::*;

/// The functions of the intrinsic `Math` a residual image calls as edge rows, by native. Their names and the Numbers
/// a call reads (a missing one is NaN, as ToNumber makes `undefined`) are the rows' (`math_function_rows`).
pub(in crate::aot::residual) const MATH_EDGES: [(Native, super::super::lower::Edge); 2] = [
    (Native::MathLog, super::super::lower::Edge::MathLog),
    (Native::MathPow, super::super::lower::Edge::MathPow),
];

/// The rows of the intrinsic `Math` (`math_function_rows`), read once: a lookup by name or native scans them.
pub(in crate::aot::residual) static MATH_ROWS: LazyLock<Vec<(&'static str, Native, u8)>> =
    LazyLock::new(|| math_function_rows().collect());

/// The edge row `Math` function `native` calls, and how many Numbers it reads.
pub(in crate::aot::residual) fn math_edge(
    native: Native,
) -> Option<(super::super::lower::Edge, usize)> {
    let (_, edge) = MATH_EDGES
        .iter()
        .find(|(function, _)| *function == native)?;
    let (.., reads) = MATH_ROWS
        .iter()
        .find(|(_, function, _)| *function == native)?;
    Some((*edge, usize::from(*reads)))
}

/// The value properties of the intrinsic `Math`: Numbers the build holds, as the realm installs them.
pub(in crate::aot::residual) use quench_runtime::vm::native_rows::MATH_CONSTANTS;

/// The methods of `Number.prototype` a residual image calls as edge rows, by name: the row, the least and most
/// argument it takes (`toFixed` takes 0..=100 fraction digits, `toPrecision` 1..=100 significant ones, `toString` a
/// radix of 2..=36; outside that they throw a RangeError, which the residual declines), and the argument an absent
/// (`undefined`) one stands for (`toPrecision`'s formats as `ToString`, which the residual declines).
pub(in crate::aot::residual) const NUMBER_METHODS: [(
    &str,
    super::super::lower::Edge,
    i64,
    i64,
    Option<i64>,
); 3] = [
    (
        "toFixed",
        super::super::lower::Edge::NumberFixed,
        0,
        MOST_FORMAT_DIGITS,
        Some(ABSENT_FRACTION_DIGITS),
    ),
    (
        "toPrecision",
        super::super::lower::Edge::NumberPrecision,
        1,
        MOST_FORMAT_DIGITS,
        None,
    ),
    (
        "toString",
        super::super::lower::Edge::NumberRadix,
        LEAST_RADIX,
        MOST_RADIX,
        Some(ABSENT_RADIX),
    ),
];

/// The radixes `toString` takes, and the one an absent radix is.
pub(in crate::aot::residual) const LEAST_RADIX: i64 = 2;

pub(in crate::aot::residual) const MOST_RADIX: i64 = 36;

pub(in crate::aot::residual) const ABSENT_RADIX: i64 = 10;

/// The fraction digits an absent argument of `toFixed` is (ToIntegerOrInfinity of `undefined`).
pub(in crate::aot::residual) const ABSENT_FRACTION_DIGITS: i64 = 0;

/// The most digits `toFixed` and `toPrecision` take.
pub(in crate::aot::residual) const MOST_FORMAT_DIGITS: i64 = 100;

/// The index of method `name` of `Number.prototype` in `NUMBER_METHODS`.
pub(in crate::aot::residual) fn number_method(name: &str) -> Option<usize> {
    NUMBER_METHODS
        .iter()
        .position(|(method, ..)| *method == name)
}

/// The value of intrinsic property `name` of `Math`, where no store replaced it: a constant's Number, or a
/// function: one the image calls as an edge row, else a builtin, whose call is a row's or declines (`builtins::call`).
pub(in crate::aot::residual) fn math_intrinsic(name: &str) -> Option<Val> {
    if MATH_CONSTANTS.iter().any(|(constant, _)| *constant == name) {
        return Some(Val::Number);
    }
    let &(_, native, _) = MATH_ROWS.iter().find(|(function, ..)| *function == name)?;
    Some(match math_edge(native) {
        Some(_) => Val::MathFunction(native),
        None => Val::Builtin(native),
    })
}

/// The `valueOf` an object of `class` reads: its prototype's method (a Static closure of the closed program) where no
/// own field shadows it; `None` where the class has none of its own (`Object.prototype`'s answers the object itself).
pub(in crate::aot::residual) fn value_of(
    program: &quench_runtime::ResidualProgram,
    facts: &super::super::heap::Facts,
    class: u32,
) -> Option<u32> {
    let atom = program.atoms.iter().position(|atom| atom == "valueOf")? as u32;
    match (facts.method(class, atom), facts.field(class, atom)) {
        (Some(Val::Closure(function)), None) => Some(*function),
        _ => None,
    }
}

/// ToNumber of a value of `kind` a Math function reads: a Number's own; a Date's time value; an object's by
/// ToPrimitive with hint number, its class's `valueOf` (`value_of`) called with it as `this`, which must answer a
/// Number (one answering an object goes on to `toString`, outside the forms). No class here defines
/// `Symbol.toPrimitive`: a symbol-keyed store is outside the residual's forms.
pub(in crate::aot::residual) fn to_number(
    cx: &Context<'_>,
    kind: &Val,
    calls: &mut Vec<super::super::kinds::Call>,
) -> Result<Val, String> {
    match kind {
        kind if kind.held_rank().is_some() => Ok(Val::Number),
        Val::Unset => Ok(Val::Unset),
        Val::Object(class) => {
            // No round has joined the class's `valueOf` yet (its prototype store), or it has none: the emitter
            // declines one it never finds (`Emitter::math_call`).
            let Some(function) = value_of(cx.program, cx.facts, *class) else {
                return Ok(Val::Unset);
            };
            calls.push((function, Vec::new(), *kind, None));
            match cx.functions.get(function as usize).and_then(Option::as_ref) {
                Some(known) if known.returns.rank().is_some() || known.returns == Val::Unset => {
                    Ok(known.returns)
                }
                Some(known) => Err(format!("a valueOf that answers {:?}", known.returns)),
                None => Ok(Val::Unset),
            }
        }
        other => Err(format!("ToNumber of {other:?}")),
    }
}

/// The global names of the intrinsic constructors (`Val::Constructor`).
pub(in crate::aot::residual) const INTRINSICS: [(&str, Intrinsic); 7] = [
    ("Date", Intrinsic::Date),
    ("Array", Intrinsic::Array),
    ("Object", Intrinsic::Object),
    ("Error", Intrinsic::Error),
    ("TypeError", Intrinsic::TypeError),
    ("RangeError", Intrinsic::RangeError),
    ("String", Intrinsic::String),
];

/// The intrinsic constructor global `name` binds.
pub(in crate::aot::residual) fn intrinsic(name: &str) -> Option<Intrinsic> {
    INTRINSICS
        .iter()
        .find(|(global, _)| *global == name)
        .map(|(_, intrinsic)| *intrinsic)
}

/// The Numbers the non-writable, non-configurable globals name (`Val::Frozen`).
pub(in crate::aot::residual) const FROZEN_NUMBERS: [(&str, f64); 2] =
    [("Infinity", f64::INFINITY), ("NaN", f64::NAN)];

/// The index among the image's arguments of the entry script's path (`quench_argument`), after the executable's.
const SCRIPT_ARGUMENT: f64 = 1.0;

/// The realm a program's global names resolve in. A program of typed-value keys is a Lua chunk (the only front-end
/// that compiles one): its front-end loads only the realm's global table, and a name the residual does not hold is
/// one it declines, not one the Node realm proves unbound (`residual::unbound_atoms`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::aot::residual) enum Realm {
    Node,
    Lua,
}

impl Realm {
    pub(in crate::aot::residual) fn of(program: &quench_runtime::ResidualProgram) -> Self {
        match program.key_rule {
            quench_runtime::bytecode::KeyRule::TypedValue => Self::Lua,
            quench_runtime::bytecode::KeyRule::CoerceToString => Self::Node,
        }
    }

    /// The value the global `name` reads in this realm, where the residual holds it.
    pub(in crate::aot::residual) fn name(self, name: &str) -> Option<Val> {
        match self {
            Self::Node => host_name(name),
            Self::Lua if name == quench_lua::compiler::GLOBAL_ENV_NAME => Some(Val::LuaGlobals),
            Self::Lua => builtins::lua_function(name),
        }
    }

    /// The image argument index 0 of the realm's argument table names: Node's `process.argv` lists the executable
    /// first, Lua's `arg` the script (`quench_lua::stdlib::ARG_TABLE_NAME`).
    pub(in crate::aot::residual) fn argument_offset(self) -> f64 {
        match self {
            Self::Node => 0.0,
            Self::Lua => SCRIPT_ARGUMENT,
        }
    }

    /// Whether an element read of the argument table at a key of kind `key` reads an argument (`undefined` past the
    /// last): at any Number of Node's, at an int32 at least 0 of Lua's, whose table holds none below the script.
    pub(in crate::aot::residual) fn reads_argument(self, key: &Val) -> bool {
        match self {
            Self::Node => key.rank().is_some(),
            Self::Lua => matches!(key, Val::Int(range) if range.min >= 0),
        }
    }
}

/// The value the Lua global `name` holds, a field of the realm's global table no store of the closed program writes:
/// the script's arguments (`arg`, the image's own, as `process.argv` is), or a host function the residual answers.
pub(in crate::aot::residual) fn lua_global(name: &str) -> Result<Val, String> {
    match name {
        quench_lua::stdlib::ARG_TABLE_NAME => Ok(Val::Argv),
        name => builtins::lua_function(name).ok_or_else(|| format!("the Lua global {name}")),
    }
}

/// The value a name the residual holds reads: an import binding's (`stdin_lines::import`), or a global host object's.
pub(in crate::aot::residual) fn host_name(name: &str) -> Option<Val> {
    match name {
        "process" => Some(Val::Process),
        "console" => Some(Val::Console),
        "Math" => Some(Val::Math),
        // The global object's `undefined`, a property no program can write (non-writable, non-configurable).
        "undefined" => Some(Val::Undefined),
        name => FROZEN_NUMBERS
            .iter()
            .position(|(global, _)| *global == name)
            .map(|at| Val::Frozen(at as u8))
            .or_else(|| intrinsic(name).map(Val::Constructor))
            .or_else(|| builtins::global(name)),
    }
}
