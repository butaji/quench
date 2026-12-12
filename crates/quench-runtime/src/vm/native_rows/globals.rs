//! The realm's global bindings of holders and `Math`'s value properties: what the install binds
//! and what the abstract realm (`staged::abstract_realm`) reads, stated once.

use super::Holder;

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
/// `prototype` object, if the rows name one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Global {
    Namespace,
    Constructor(Option<Holder>),
}

/// The holders the realm binds as globals, by global name.
pub const GLOBAL_HOLDERS: [(&str, Holder, Global); 12] = [
    ("Math", Holder::Math, Global::Namespace),
    ("Reflect", Holder::Reflect, Global::Namespace),
    ("JSON", Holder::Json, Global::Namespace),
    (
        "Array",
        Holder::ArrayConstructor,
        Global::Constructor(Some(Holder::ArrayPrototype)),
    ),
    (
        "String",
        Holder::StringConstructor,
        Global::Constructor(Some(Holder::StringPrototype)),
    ),
    (
        "Number",
        Holder::NumberConstructor,
        Global::Constructor(Some(Holder::NumberPrototype)),
    ),
    (
        "Object",
        Holder::ObjectConstructor,
        Global::Constructor(Some(Holder::ObjectPrototype)),
    ),
    (
        "Date",
        Holder::DateConstructor,
        Global::Constructor(Some(Holder::DatePrototype)),
    ),
    (
        "Symbol",
        Holder::SymbolConstructor,
        Global::Constructor(Some(Holder::SymbolPrototype)),
    ),
    ("Proxy", Holder::ProxyConstructor, Global::Constructor(None)),
    (
        "Promise",
        Holder::PromiseConstructor,
        Global::Constructor(Some(Holder::PromisePrototype)),
    ),
    (
        "Uint8Array",
        Holder::Uint8ArrayConstructor,
        Global::Constructor(Some(Holder::Uint8ArrayPrototype)),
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
