//! The analysis that decides what a raise throws (`thrown_of`, `raised`) and what a host edge throws (`host_throws`),
//! over the solve's slots and effects. The kinds and the catch sets they make are `quench_facts::thrown`.

use super::abstract_frame::{Effect, Slot};
use super::abstract_stage::Abstract;
use crate::ValueType;
use crate::typed_ir::Type;
use quench_facts::host_edges::{CLOCK, INPUT, LINE, TEXT};
use quench_facts::thrown::{Caught, Thrown};

/// Whether a value of `ty` may be a Number, which some of the languages `ty` keeps may be (`retain_languages`).
fn may_be_number(ty: Type) -> bool {
    let number = Type::NUMBER.language_bits().unwrap_or(0);
    !ty.retain_languages(number).is_subtype(Type::NEVER)
}

/// The kind of the value `slot` holds. `NEVER` (no path throws it) is `Other`.
pub fn thrown_of(stage: &Abstract, slot: Slot) -> Thrown {
    if slot.ty == Type::NEVER {
        Thrown::Other
    } else if slot.ty.is_subtype(Type::NUMBER) {
        Thrown::Number
    } else if slot.ty.is_subtype(Type::language(ValueType::String)) {
        Thrown::Text
    } else if stage.only_error_records(slot) {
        Thrown::ErrorRecord
    } else if may_be_number(slot.ty) {
        Thrown::Mixed
    } else {
        Thrown::Other
    }
}

/// The kinds a raise of `slot` leaves to a handler: none where no path throws it.
pub fn raised(stage: &Abstract, slot: Slot) -> Caught {
    if slot.ty == Type::NEVER {
        Caught::NONE
    } else {
        Caught::of(thrown_of(stage, slot))
    }
}

/// The throws of the host edge family `effect` is realized by, `None` where `effect` is no host edge. A host row throws
/// what its family declares here, and nothing else.
pub fn host_throws(effect: Effect) -> Option<Caught> {
    match effect {
        Effect::Line => Some(LINE),
        Effect::Input(_) => Some(INPUT),
        Effect::Clock | Effect::TimeValue => Some(CLOCK),
        Effect::TextNumber(_) | Effect::Concatenate(_) => Some(TEXT),
        _ => None,
    }
}
