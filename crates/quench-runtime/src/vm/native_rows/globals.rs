//! The realm's global bindings of holders and `Math`'s value properties: what the install binds
//! and what the abstract realm (`staged::abstract_realm`) reads, stated once.

use super::Holder;
use crate::bytecode::Atom;
use crate::vm::static_atoms::atom;
use crate::staged::error_class::ErrorClass;

/// The value properties of `Math` (non-writable, non-configurable), in the order Node lists them.
pub const MATH_CONSTANTS: [(Atom, f64); 8] = [
    (atom("E"), std::f64::consts::E),
    (atom("LN10"), std::f64::consts::LN_10),
    (atom("LN2"), std::f64::consts::LN_2),
    (atom("LOG10E"), std::f64::consts::LOG10_E),
    (atom("LOG2E"), std::f64::consts::LOG2_E),
    (atom("PI"), std::f64::consts::PI),
    (atom("SQRT1_2"), std::f64::consts::FRAC_1_SQRT_2),
    (atom("SQRT2"), std::f64::consts::SQRT_2),
];

/// What a global holder is: a namespace object, or a constructor function with the holder of its
/// `prototype` object, if the rows name one, and what its construction makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Global {
    Namespace,
    Constructor(Option<Holder>, Made),
}

/// What constructing a realm constructor makes, as far as running no guest code: a fresh record
/// of its prototype holding its arguments as elements, or a lone Number's holes (`Array`), its object argument or else a
/// fresh record (`Object`), a fresh record of its prototype holding a time value, a Number (`Date`;
/// called, it answers a String), a record of an Error class holding its message (`Error` and its siblings), or what
/// code the abstract solve does not see makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    Elements,
    Wraps,
    Time,
    Error(ErrorClass),
    Opaque,
}

/// The holders the realm binds as globals, by global name.
pub const GLOBAL_HOLDERS: [(Atom, Holder, Global); 12] = [
    (atom("Math"), Holder::Math, Global::Namespace),
    (atom("Reflect"), Holder::Reflect, Global::Namespace),
    (atom("JSON"), Holder::Json, Global::Namespace),
    (
        atom("Array"),
        Holder::ArrayConstructor,
        Global::Constructor(Some(Holder::ArrayPrototype), Made::Elements),
    ),
    (
        atom("String"),
        Holder::StringConstructor,
        Global::Constructor(Some(Holder::StringPrototype), Made::Opaque),
    ),
    (
        atom("Number"),
        Holder::NumberConstructor,
        Global::Constructor(Some(Holder::NumberPrototype), Made::Opaque),
    ),
    (
        atom("Object"),
        Holder::ObjectConstructor,
        Global::Constructor(Some(Holder::ObjectPrototype), Made::Wraps),
    ),
    (
        atom("Date"),
        Holder::DateConstructor,
        Global::Constructor(Some(Holder::DatePrototype), Made::Time),
    ),
    (
        atom("Symbol"),
        Holder::SymbolConstructor,
        Global::Constructor(Some(Holder::SymbolPrototype), Made::Opaque),
    ),
    (
        atom("Proxy"),
        Holder::ProxyConstructor,
        Global::Constructor(None, Made::Opaque),
    ),
    (
        atom("Promise"),
        Holder::PromiseConstructor,
        Global::Constructor(Some(Holder::PromisePrototype), Made::Opaque),
    ),
    (
        atom("Uint8Array"),
        Holder::Uint8ArrayConstructor,
        Global::Constructor(Some(Holder::Uint8ArrayPrototype), Made::Opaque),
    ),
];

impl Holder {
    /// The global name the realm binds this holder under (`GLOBAL_HOLDERS`).
    pub fn global_name(self) -> Atom {
        GLOBAL_HOLDERS
            .iter()
            .find(|(_, holder, _)| *holder == self)
            .map(|(name, ..)| *name)
            .expect("a holder the realm binds as a global")
    }

    /// What this holder is as a global, where the realm binds it as one.
    pub fn global(self) -> Option<Global> {
        GLOBAL_HOLDERS
            .iter()
            .find(|(_, holder, _)| *holder == self)
            .map(|(.., global)| *global)
    }
}
