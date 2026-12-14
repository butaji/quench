//! TypeScript declared types as facts of a closed solve. A declared parameter or return type is a
//! seed, not a proof: TypeScript is unsound, and a caller can pass any value through a cast. So a
//! declaration narrows only what the solver knows nothing about (`Slot::ANY`). A slot a caller
//! passed with a known type keeps that type, even where the declaration contradicts it, and so does
//! a slot whose declared set is empty or names no closed set.

use super::super::abstract_frame::Slot;
use super::super::abstract_flow::Solved;
use super::super::abstract_stage::Abstract;
use super::super::program_set::ProgramSet;
use crate::typed_ir::{ANY_LANGUAGES, Type};

/// The language set naming no language type: a declared set of it is empty, so it seeds nothing.
const NO_LANGUAGES: u16 = 0;

/// The declared language set of parameter `parameter` (its argument index) of function `global`, as a
/// `Type`. `None` where the parameter is undeclared, names no closed set, or declares an empty one.
pub(in crate::staged) fn declared_seed(
    set: &ProgramSet<'_>,
    global: u32,
    parameter: usize,
) -> Option<Type> {
    let languages = *set.record(global).declared_parameters().get(parameter)?;
    usable(languages)
}

/// `languages` as a declared type, where it names a closed, non-empty set of language types.
fn usable(languages: u16) -> Option<Type> {
    (languages != ANY_LANGUAGES && languages != NO_LANGUAGES).then(|| Type::languages(languages))
}

/// `slot` narrowed to the declared type `declared`, where the callers left it unknown (`Slot::ANY`).
/// Any other slot keeps its value and type: a known type that contradicts the declaration wins.
pub(in crate::staged) fn meet_declared(slot: Slot, declared: Type) -> Slot {
    if slot != Slot::ANY {
        return slot;
    }
    Slot {
        ty: declared,
        ..slot
    }
}

/// The entry value of parameter `parameter` of function `global`, as a call passes it (`argument`).
/// Closed solves only: there every caller is analysed, so the declaration is a fact to agree with.
pub(in crate::staged) fn parameter_entry(
    stage: &Abstract,
    set: &ProgramSet<'_>,
    global: u32,
    parameter: usize,
    argument: Slot,
) -> Slot {
    if !stage.closed() {
        return argument;
    }
    match declared_seed(set, global, parameter) {
        Some(declared) => meet_declared(argument, declared),
        None => argument,
    }
}

/// Narrows what function `global` returns to its declared return type, on a closed solve. An `async`
/// function or a generator returns an object, not the value its body returns, so it is left alone.
pub(in crate::staged) fn narrow_return(
    stage: &Abstract,
    set: &ProgramSet<'_>,
    global: u32,
    solved: &mut Solved,
) {
    if !stage.closed() {
        return;
    }
    let header = set.header(global);
    if header.is_async || header.is_generator {
        return;
    }
    let Some(start) = header.source_span.map(|span| span.start) else {
        return;
    };
    let file = set.file(global);
    let Some(declared) = set.program(file).declared_types.as_deref() else {
        return;
    };
    let Some(signature) = declared.signatures.iter().find(|signature| signature.start == start)
    else {
        return;
    };
    if let Some(returns) = usable(signature.returns) {
        solved.returned = meet_declared(solved.returned, returns);
    }
}
