//! The kind a record's flags name, read back from the bits `write_function_signature` and
//! `write_function_header` write.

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
pub(super) fn kind_of_flags(flags: KindFlags) -> Result<crate::bytecode::FunctionKind, String> {
    use crate::bytecode::{Body, Enclosure, FunctionKind, Heritage};
    let body = Body::of(flags.is_async, flags.is_generator);
    let plain = body == Body::Plain;
    let KindFlags {
        arrow,
        class_constructor,
        class_initializer,
        derived,
        constructible,
        ..
    } = flags;
    let kind = match (arrow, class_constructor, class_initializer) {
        (true, false, _) if !flags.is_generator && !derived && !constructible => {
            FunctionKind::Arrow(body, Enclosure::of(class_initializer))
        }
        (false, false, true) if plain && !derived && !constructible => {
            FunctionKind::ClassInitializer
        }
        (false, true, false) if plain && constructible => FunctionKind::Constructor(if derived {
            Heritage::Derived
        } else {
            Heritage::Base
        }),
        (false, false, false) if plain && !derived && constructible => {
            FunctionKind::Ordinary(Body::Plain)
        }
        (false, false, false) if !derived && !constructible => FunctionKind::Method(body),
        _ => return Err("impossible function kind flags".into()),
    };
    Ok(kind)
}
