//! The intrinsic values a residual image reads: `Math`, `Number.prototype`, the intrinsic constructors and globals, and the
//! `valueOf` a Number is read through (`to_number`).
use super::*;

/// The functions of the intrinsic `Math` a residual image calls as edge rows, by native. Their names and the Numbers
/// a call reads (a missing one is NaN, as ToNumber makes `undefined`) are the rows' (`math_function_rows`).
const MATH_EDGES: [(Native, super::lower::Edge); 2] = [
    (Native::MathLog, super::lower::Edge::MathLog),
    (Native::MathPow, super::lower::Edge::MathPow),
];

/// The rows of the intrinsic `Math` (`math_function_rows`), read once: a lookup by name or native scans them.
static MATH_ROWS: LazyLock<Vec<(&'static str, Native, u8)>> =
    LazyLock::new(|| math_function_rows().collect());

/// The edge row `Math` function `native` calls, and how many Numbers it reads.
pub(in crate::aot::residual) fn math_edge(native: Native) -> Option<(super::lower::Edge, usize)> {
    let (_, edge) = MATH_EDGES
        .iter()
        .find(|(function, _)| *function == native)?;
    let (.., reads) = MATH_ROWS
        .iter()
        .find(|(_, function, _)| *function == native)?;
    Some((*edge, usize::from(*reads)))
}

/// The value properties of the intrinsic `Math` (non-writable, non-configurable): Numbers the build holds.
pub(in crate::aot::residual) const MATH_CONSTANTS: [(&str, f64); 8] = [
    ("E", std::f64::consts::E),
    ("LN10", std::f64::consts::LN_10),
    ("LN2", std::f64::consts::LN_2),
    ("LOG10E", std::f64::consts::LOG10_E),
    ("LOG2E", std::f64::consts::LOG2_E),
    ("PI", std::f64::consts::PI),
    ("SQRT1_2", std::f64::consts::FRAC_1_SQRT_2),
    ("SQRT2", std::f64::consts::SQRT_2),
];

/// The methods of `Number.prototype` a residual image calls as edge rows, by name: the row, and the least and most
/// argument it takes (`toFixed` takes 0..=100 fraction digits, `toPrecision` 1..=100 significant ones, `toString` a
/// radix of 2..=36; outside that they throw a RangeError, which the residual declines).
pub(in crate::aot::residual) const NUMBER_METHODS: [(&str, super::lower::Edge, i64, i64); 3] = [
    (
        "toFixed",
        super::lower::Edge::NumberFixed,
        0,
        MOST_FORMAT_DIGITS,
    ),
    (
        "toPrecision",
        super::lower::Edge::NumberPrecision,
        1,
        MOST_FORMAT_DIGITS,
    ),
    (
        "toString",
        super::lower::Edge::NumberRadix,
        LEAST_RADIX,
        MOST_RADIX,
    ),
];
/// The radixes `toString` takes.
const LEAST_RADIX: i64 = 2;
const MOST_RADIX: i64 = 36;
/// The most digits `toFixed` and `toPrecision` take.
pub(in crate::aot::residual) const MOST_FORMAT_DIGITS: i64 = 100;

/// The index of method `name` of `Number.prototype` in `NUMBER_METHODS`.
pub(super) fn number_method(name: &str) -> Option<usize> {
    NUMBER_METHODS
        .iter()
        .position(|(method, ..)| *method == name)
}

/// The value of intrinsic property `name` of `Math`, where no store replaced it: a constant's Number, or a
/// function the image calls as an edge row.
pub(in crate::aot::residual) fn math_intrinsic(name: &str) -> Option<Val> {
    if MATH_CONSTANTS.iter().any(|(constant, _)| *constant == name) {
        return Some(Val::Number);
    }
    let &(_, native, _) = MATH_ROWS.iter().find(|(function, ..)| *function == name)?;
    if math_edge(native).is_some() {
        return Some(Val::MathFunction(native));
    }
    builtins::math_row(native).map(|_| Val::Builtin(native))
}

/// The `valueOf` an object of `class` reads: its prototype's method (a Static closure of the closed program) where no
/// own field shadows it; `None` where the class has none of its own (`Object.prototype`'s answers the object itself).
pub(in crate::aot::residual) fn value_of(
    program: &quench_runtime::ResidualProgram,
    facts: &super::heap::Facts,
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
    calls: &mut Vec<super::kinds::Call>,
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
            calls.push((function, Vec::new(), kind.clone(), None));
            match cx.functions.get(function as usize).and_then(Option::as_ref) {
                Some(known) if known.returns.rank().is_some() || known.returns == Val::Unset => {
                    Ok(known.returns.clone())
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
fn intrinsic(name: &str) -> Option<Intrinsic> {
    INTRINSICS
        .iter()
        .find(|(global, _)| *global == name)
        .map(|(_, intrinsic)| *intrinsic)
}

/// The properties of intrinsic and host objects whose reads the residual forms model, by name: each a method or
/// field the build gives a kind of its own (`ops::field`, `heap::array_field`, `stdin_lines`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::aot::residual) enum Property {
    Argv,
    Log,
    Bind,
    CharCodeAt,
    CharAt,
    Substr,
    Push,
    Pop,
    Join,
    Input,
    CrlfDelay,
}

/// The name of each `Property`.
pub(in crate::aot::residual) const PROPERTIES: [(&str, Property); 11] = [
    ("argv", Property::Argv),
    ("log", Property::Log),
    ("bind", Property::Bind),
    ("charCodeAt", Property::CharCodeAt),
    ("charAt", Property::CharAt),
    ("substr", Property::Substr),
    ("push", Property::Push),
    ("pop", Property::Pop),
    ("join", Property::Join),
    ("input", Property::Input),
    ("crlfDelay", Property::CrlfDelay),
];

/// The modelled property `name` names (`None` for any other name, or none).
pub(in crate::aot::residual) fn property(name: Option<&str>) -> Option<Property> {
    let name = name?;
    PROPERTIES
        .iter()
        .find(|(property, _)| *property == name)
        .map(|(_, property)| *property)
}

/// The Numbers the non-writable, non-configurable globals name (`Val::Frozen`).
pub(in crate::aot::residual) const FROZEN_NUMBERS: [(&str, f64); 2] =
    [("Infinity", f64::INFINITY), ("NaN", f64::NAN)];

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

/// The value a global name reads: a host object the residual holds, or, for a name no binding of the realm holds
/// (`kinds::unbound`), `undefined` under `typeof` and the ReferenceError its read raises otherwise.
pub(super) fn load_name(cx: &Context<'_>, instruction: WideInstruction) -> Result<Val, String> {
    let atom = instruction.atom_index();
    let name = cx.program.atoms.get(atom as usize);
    match name.and_then(|name| host_name(name)) {
        Some(value) => Ok(value),
        None if super::kinds::unbound(atom) && instruction.op().loads_name_for_typeof() => {
            Ok(Val::Undefined)
        }
        None if super::kinds::unbound(atom) => Ok(Val::Failure),
        None => Err(format!("the global {name:?}")),
    }
}
