//! A value whose kind paths disagree on (`Val::Dynamic`): one word that says what it holds, as an engine's boxed value
//! does. Where a join of two kinds has no other arm (an `sc_Pair`'s `car`, a pair on some paths and a symbol, a Number
//! or `null` on others), each kind boxes into the word at the join (`Emitter::conform`), and a use that needs one kind
//! reads the word's tag: a `typeof` test answers from it, and a use of one kind checks it, the run restarting as the
//! engine's where it holds another (`heap::assume`), so the check is an exact fallback, made once per use.
//!
//! The word's encoding and its rows are `staged::residual_word`'s.
use super::kinds::Context;
use super::kinds::Val;
use oxc_ast::ast::BinaryOperator as B;
use quench_runtime::bytecode::{FieldLookup, ImmediateRole, WideInstruction};
use std::cell::Cell;

std::thread_local! {
    /// Whether joins box (`joined`): only once the solve over copies has failed (`kinds::analyze`), so a program the
    /// copies make monomorphic keeps its unboxed kinds.
    static ADMITTED: Cell<bool> = const { Cell::new(false) };
}

/// Sets whether joins box, for the solves that follow.
pub(super) fn admit(admitted: bool) {
    ADMITTED.with(|cell| cell.set(admitted));
}

/// Whether joins box.
pub(super) fn admitted() -> bool {
    ADMITTED.with(Cell::get)
}

/// Whether a value of `kind` boxes into a dynamic word: a Number, a boolean, `null`, `undefined`, a string, an object
/// of known classes, or a dynamic word. A kind whose word holds two values alike (`undefined` and `null` as 0, a hole
/// as NaN) does not: the box could not tell them apart.
pub(super) fn boxable(kind: &Val) -> bool {
    match kind {
        Val::Dynamic(_)
        | Val::Null
        | Val::Undefined
        | Val::Bool(_)
        | Val::Frozen(_)
        | Val::Boolean
        | Val::Object(_)
        | Val::Ref(_)
        | Val::Union(_, false) => true,
        Val::Wrapped(_) => false,
        kind => kind.string() || kind.rank().is_some(),
    }
}

/// The classes of the objects a boxable kind may hold.
pub(super) fn classes(kind: &Val) -> Vec<u32> {
    match kind {
        Val::Dynamic(classes) | Val::Union(classes, _) => classes.get().to_vec(),
        kind => kind.class().into_iter().collect(),
    }
}

/// The join of two kinds no other arm of `Val::merged` joins: a dynamic word of both's classes, where joins box and
/// both kinds do.
pub(super) fn joined(left: &Val, right: &Val) -> Option<Val> {
    if !(admitted() && boxable(left) && boxable(right)) {
        return None;
    }
    let mut held = classes(left);
    held.extend(classes(right));
    held.sort_unstable();
    held.dedup();
    Some(Val::Dynamic(held.into()))
}

/// The join of a dynamic word with any kind, ahead of every other arm of `Val::merged`: the word, where the kind boxes
/// into it, else `Top`. `None` where neither is a word.
pub(super) fn into_word(left: &Val, right: &Val) -> Option<Val> {
    (matches!(left, Val::Dynamic(_)) || matches!(right, Val::Dynamic(_)))
        .then(|| joined(left, right).unwrap_or(Val::Top))
}

/// How a strict (in)equality compares a dynamic word with a value of another kind.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Identity {
    /// A kind of single words (neither a Number nor a string nor a word): the words are equal exactly where the values
    /// are.
    Word,
    /// A Number: where the word holds a Number, by its binary64 (NaN unequal, the zeros equal).
    Number,
    /// A string: where the word holds a string value, by its units.
    String,
}

/// How a comparison by `operator` of `left` and `right` compares a dynamic word with the other, where it is a strict
/// (in)equality of one with a value of another boxable kind.
pub(super) fn identity(operator: u32, left: &Val, right: &Val) -> Option<Identity> {
    let ((Val::Dynamic(_), other) | (other, Val::Dynamic(_))) = (left, right) else {
        return None;
    };
    if !super::ops::strict(operator) || !boxable(other) || matches!(other, Val::Dynamic(_)) {
        return None;
    }
    Some(match other {
        kind if kind.rank().is_some() => Identity::Number,
        kind if kind.string() => Identity::String,
        _ => Identity::Word,
    })
}

/// The kind a use of one kind reads a dynamic word as, once its check holds (`Emitter::objects_assumed`): an object of
/// its classes; `None` for any other kind, or a word that holds no object.
pub(super) fn as_objects(kind: &Val) -> Option<Val> {
    let Val::Dynamic(classes) = kind else {
        return None;
    };
    Some(match classes.get()[..] {
        [] => return None,
        [class] => Val::Object(class),
        _ => Val::Union(classes.clone(), false),
    })
}

/// The register a use of one kind reads a dynamic word from, and the kind it reads it as: a field read's base an
/// object of its classes (a string, for a `length` no class holds), an arithmetic or relational operand a Number. The
/// use checks the word once (`Emitter::assume`), the run restarting as the engine's where it holds another kind, and
/// the register holds that kind from there on: the check proves it for every later use.
pub(super) fn assumed(
    cx: &Context<'_>,
    instruction: WideInstruction,
    state: &[Val],
) -> Option<(usize, Val)> {
    let dynamic = |register: u16| {
        let register = usize::from(register);
        matches!(state.get(register), Some(Val::Dynamic(_))).then(|| (register, &state[register]))
    };
    if let Some(FieldLookup::Atom { atom, base, .. }) = instruction.field_lookup() {
        let (register, kind) = dynamic(base.register_index()?)?;
        let classes = classes(kind);
        let length = cx.program.atoms.get(atom as usize) == Some("length")
            && classes
                .iter()
                .all(|class| cx.facts.field(*class, atom).is_none());
        return Some((register, if length { Val::Str } else { as_objects(kind)? }));
    }
    let binary = instruction.op().immediate_role() == ImmediateRole::BinaryOperator
        || quench_runtime::staged::meaning::is_jump_binary_false(instruction);
    if !binary || !numeric_operator(instruction.binary_operator_field()) {
        return None;
    }
    [instruction.operand_b(), instruction.operand_c()]
        .into_iter()
        .find_map(|operand| dynamic(operand.register_index()?))
        .map(|(register, _)| (register, Val::Number))
}

/// Whether binary operator `operator` reads a Number operand as its Number: arithmetic and the relations.
fn numeric_operator(operator: u32) -> bool {
    super::ops::reads_text_as_number(operator)
        || [
            B::Addition,
            B::LessThan,
            B::LessEqualThan,
            B::GreaterThan,
            B::GreaterEqualThan,
        ]
        .iter()
        .any(|op| *op as u32 == operator)
}
