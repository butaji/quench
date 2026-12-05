//! The global names a residual image reads: intrinsic constructors, frozen Numbers and host objects.
use super::*;

/// The global names of the intrinsic constructors (`Val::Constructor`).
pub(crate) const INTRINSICS: [(&str, Intrinsic); 7] = [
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

/// The Numbers the non-writable, non-configurable globals name (`Val::Frozen`).
pub(crate) const FROZEN_NUMBERS: [(&str, f64); 2] =
    [("Infinity", f64::INFINITY), ("NaN", f64::NAN)];

/// The value a name the residual holds reads: an import binding's (`stdin_lines::import`), or a global host object's.
pub(crate) fn host_name(name: &str) -> Option<Val> {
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
        None if kinds::unbound(atom) && instruction.op().loads_name_for_typeof() => {
            Ok(Val::Undefined)
        }
        None if kinds::unbound(atom) => Ok(Val::Failure),
        None => Err(format!("the global {name:?}")),
    }
}
