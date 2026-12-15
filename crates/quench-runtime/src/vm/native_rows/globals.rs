//! The realm's global bindings of holders and `Math`'s value properties: what the install binds
//! and what the abstract realm (`staged::abstract_realm`) reads, stated once.

use super::Holder;
use crate::staged::error_class::ErrorClass;

/// The value properties of `Math` (non-writable, non-configurable), in the order Node lists them.
pub const MATH_CONSTANTS: [(&str, f64); 8] = [
    ("E", std::f64::consts::E),
    ("LN10", std::f64::consts::LN_10),
    ("LN2", std::f64::consts::LN_2),
    ("LOG10E", std::f64::consts::LOG10_E),
    ("LOG2E", std::f64::consts::LOG2_E),
    ("PI", std::f64::consts::PI),
    ("SQRT1_2", std::f64::consts::FRAC_1_SQRT_2),
    ("SQRT2", std::f64::consts::SQRT_2),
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
pub const GLOBAL_HOLDERS: [(&str, Holder, Global); 12] = [
    ("Math", Holder::Math, Global::Namespace),
    ("Reflect", Holder::Reflect, Global::Namespace),
    ("JSON", Holder::Json, Global::Namespace),
    (
        "Array",
        Holder::ArrayConstructor,
        Global::Constructor(Some(Holder::ArrayPrototype), Made::Elements),
    ),
    (
        "String",
        Holder::StringConstructor,
        Global::Constructor(Some(Holder::StringPrototype), Made::Opaque),
    ),
    (
        "Number",
        Holder::NumberConstructor,
        Global::Constructor(Some(Holder::NumberPrototype), Made::Opaque),
    ),
    (
        "Object",
        Holder::ObjectConstructor,
        Global::Constructor(Some(Holder::ObjectPrototype), Made::Wraps),
    ),
    (
        "Date",
        Holder::DateConstructor,
        Global::Constructor(Some(Holder::DatePrototype), Made::Time),
    ),
    (
        "Symbol",
        Holder::SymbolConstructor,
        Global::Constructor(Some(Holder::SymbolPrototype), Made::Opaque),
    ),
    (
        "Proxy",
        Holder::ProxyConstructor,
        Global::Constructor(None, Made::Opaque),
    ),
    (
        "Promise",
        Holder::PromiseConstructor,
        Global::Constructor(Some(Holder::PromisePrototype), Made::Opaque),
    ),
    (
        "Uint8Array",
        Holder::Uint8ArrayConstructor,
        Global::Constructor(Some(Holder::Uint8ArrayPrototype), Made::Opaque),
    ),
];

impl Holder {
    /// The global name the realm binds this holder under (`GLOBAL_HOLDERS`).
    pub fn global_name(self) -> &'static str {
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
