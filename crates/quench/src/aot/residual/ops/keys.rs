//! The program's key rule specialized to the keys the build holds (`KeyRule::classify`): an indexed access whose key
//! the rule names a property of is the named access of that atom, decided here once, with no test left in the code.
use super::*;
use quench_runtime::bytecode::{KeyClass, KeyType, ResidualProgram};

/// What an indexed access is at a key of the kind the build holds (`keyed`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::aot::residual) enum Keyed {
    /// The named access of the atom a Static string key spells.
    Named(u32),
    /// An element access: the key rule leaves the key to it (ECMAScript's `ToPropertyKey`).
    Element,
    /// A value-keyed entry of a table under typed-value keys (`KeyClass::Valued`): only the script's arguments
    /// (`Realm::reads_argument`) hold such entries the residual reads; any other access declines.
    Valued,
    /// A key no round has solved yet, whose access waits for it.
    Unsolved,
}

/// The type of a key of kind `key` as a key rule reads it: `undefined` (Lua's `nil`) is no key, any string a string,
/// any other kind a value.
fn key_type(key: &Val) -> KeyType {
    match key {
        Val::Undefined => KeyType::Absent,
        key if key.string() => KeyType::String,
        _ => KeyType::Value,
    }
}

/// What an indexed access at a key of kind `key` is under `program`'s key rule: the classification the interpreter
/// runs per access (`KeyRule::classify`), run once on the key's kind. A key the rule names a property of is that
/// property's named access where the build holds it as a Static text an atom spells; any other key the rule does not
/// leave to the element access declines.
pub(in crate::aot::residual) fn keyed(
    program: &ResidualProgram,
    key: &Val,
) -> Result<Keyed, String> {
    match (program.key_rule.classify(key_type(key)), key) {
        (KeyClass::Coerced, _) => Ok(Keyed::Element),
        (_, Val::Unset) => Ok(Keyed::Unsolved),
        (KeyClass::Valued, _) => Ok(Keyed::Valued),
        (KeyClass::Named, Val::Text(text)) => program
            .atoms
            .iter()
            .position(|atom| *atom == *text.get())
            .map(|atom| Keyed::Named(atom as u32))
            .ok_or_else(|| {
                format!(
                    "the table key {:?}, which no atom of the program spells",
                    text.get()
                )
            }),
        (class, key) => Err(format!(
            "a table key of {key:?} ({class:?}), which the build holds as no Static string"
        )),
    }
}
