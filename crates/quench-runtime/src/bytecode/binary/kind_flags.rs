//! The kind a record's flags name, read back from the bits `write_function_signature` and
//! `write_function_header` write.

use crate::bytecode::{Body, Enclosure, FunctionKind, Heritage};

/// The flags a record's kind is written as (`write_function_signature`, `write_function_header`).
#[derive(Clone, Copy)]
pub(super) struct KindFlags {
    pub(super) arrow: bool,
    pub(super) is_async: bool,
    pub(super) is_generator: bool,
    pub(super) class_constructor: bool,
    pub(super) derived: bool,
    pub(super) constructible: bool,
    pub(super) class_initializer: bool,
}

/// The kind the flags name. A combination no kind takes is an error.
pub(super) fn kind_of_flags(flags: KindFlags) -> Result<FunctionKind, String> {
    let body = Body::of(flags.is_async, flags.is_generator);
    let kind = if flags.arrow {
        arrow_kind(flags, body)
    } else {
        non_arrow_kind(flags, body)
    };
    kind.ok_or_else(|| "impossible function kind flags".into())
}

/// An arrow function: never a class member, generator, derived, or constructible.
fn arrow_kind(flags: KindFlags, body: Body) -> Option<FunctionKind> {
    let plain_arrow = !flags.class_constructor
        && !flags.is_generator
        && !flags.derived
        && !flags.constructible;
    plain_arrow.then(|| FunctionKind::Arrow(body, Enclosure::of(flags.class_initializer)))
}

/// A function that is not an arrow: a class initializer, constructor, ordinary function, or method.
fn non_arrow_kind(flags: KindFlags, body: Body) -> Option<FunctionKind> {
    let plain = body == Body::Plain;
    let KindFlags {
        class_constructor,
        class_initializer,
        derived,
        constructible,
        ..
    } = flags;
    match (class_constructor, class_initializer) {
        (false, true) => {
            (plain && !derived && !constructible).then_some(FunctionKind::ClassInitializer)
        }
        (true, false) => (plain && constructible).then(|| {
            FunctionKind::Constructor(if derived {
                Heritage::Derived
            } else {
                Heritage::Base
            })
        }),
        (false, false) => plain_function_kind(plain, derived, constructible, body),
        _ => None,
    }
}

/// A function that is neither a class member nor an arrow: ordinary when plain and constructible,
/// else a method when it is neither derived nor constructible.
fn plain_function_kind(
    plain: bool,
    derived: bool,
    constructible: bool,
    body: Body,
) -> Option<FunctionKind> {
    if plain && !derived && constructible {
        Some(FunctionKind::Ordinary(Body::Plain))
    } else if !derived && !constructible {
        Some(FunctionKind::Method(body))
    } else {
        None
    }
}
