//! A value whose kind paths disagree on (`Val::Dynamic`): one word that says what it holds, as an engine's boxed value
//! does. Where a join of two kinds has no other arm (an `sc_Pair`'s `car`, a pair on some paths and a symbol, a Number
//! or `null` on others), each kind boxes into the word at the join (`Emitter::conform`), and a use that needs one kind
//! reads the word's tag: a `typeof` test answers from it, and a use of one kind checks it, the run restarting as the
//! engine's where it holds another (`heap::Run::assume`), so the check is an exact fallback, made once per use.
//!
//! The word's encoding and its rows are `staged::residual_word`'s.
use super::kinds::Context;
use super::kinds::Val;
use oxc_ast::ast::BinaryOperator as B;
use quench_runtime::bytecode::{FieldLookup, Operand, Traits, WideInstruction};
use quench_runtime::staged::Operation;
use quench_runtime::staged::meaning_residual::{is_get_index_opcode, is_set_index_opcode};
use quench_runtime::staged::residual_word as word;
use std::cell::Cell;

std::thread_local! {
    /// Whether joins box (`joined`): only once copies cannot make the kinds agree (`kinds::analyze_copies`), so a
    /// program the copies make monomorphic keeps its unboxed kinds.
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

/// Whether a value of `kind` boxes into a dynamic word: a Number, a boolean, `null`, `undefined`, a string (or `null`
/// or `undefined`), an object of known classes (or `null` or `undefined`, words apart), an int32 or absent value, an
/// array (of one site or several), or a dynamic word. A kind whose word holds two values alike (`undefined` and `null` as 0) does not: the box could not tell them
/// apart.
pub(super) fn boxable(kind: &Val) -> bool {
    match kind {
        Val::Dynamic(..)
        | Val::Null
        | Val::Undefined
        | Val::Bool(_)
        | Val::Frozen(_)
        | Val::Boolean
        | Val::Object(_)
        | Val::Ref(_)
        | Val::Union(..)
        | Val::Optional(..)
        | Val::NullishStr
        | Val::Array(..)
        | Val::Arrays(_) => true,
        Val::Wrapped(_) => false,
        kind => kind.string() || kind.rank().is_some(),
    }
}

/// The classes of the objects a boxable kind may hold.
pub(super) fn classes(kind: &Val) -> Vec<u32> {
    match kind {
        Val::Dynamic(classes, _) | Val::Union(classes, _) => classes.get().to_vec(),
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
    let mut arrays = sites(left);
    arrays.extend(sites(right));
    arrays.sort_unstable();
    arrays.dedup();
    Some(Val::Dynamic(held.into(), arrays.into()))
}

/// The array literal sites a boxable kind may hold.
fn sites(kind: &Val) -> Vec<(u32, u32)> {
    match kind {
        Val::Dynamic(_, sites) => sites.get().to_vec(),
        Val::Array(function, pc) => vec![(*function, *pc)],
        Val::Arrays(sites) => sites.get().to_vec(),
        _ => Vec::new(),
    }
}

/// The join of a dynamic word with any kind, ahead of every other arm of `Val::merged`: the word, where the kind boxes
/// into it, else `Top`. `None` where neither is a word.
pub(super) fn into_word(left: &Val, right: &Val) -> Option<Val> {
    (matches!(left, Val::Dynamic(..)) || matches!(right, Val::Dynamic(..)))
        .then(|| joined(left, right).unwrap_or(Val::Top))
}

/// How a strict (in)equality compares a dynamic word with a value of another kind, or with another word.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Identity {
    /// Another dynamic word: equal words are equal values (but NaN's), and two Numbers compare as binary64s, two
    /// strings by their units.
    Words,
    /// A kind of single words (neither a Number nor a string nor a word): the words are equal exactly where the values
    /// are.
    Word,
    /// A Number: where the word holds a Number, by its binary64 (NaN unequal, the zeros equal).
    Number,
    /// A string: where the word holds a string value, by its units.
    String,
}

/// How a comparison by `operator` of `left` and `right` compares a dynamic word with the other, where it is a strict
/// (in)equality of one with another word or a value of another boxable kind.
pub(super) fn identity(operator: u32, left: &Val, right: &Val) -> Option<Identity> {
    let ((Val::Dynamic(..), other) | (other, Val::Dynamic(..))) = (left, right) else {
        return None;
    };
    let by_word = super::ops::equality(operator).is_some_and(super::ops::Equality::by_word);
    if !by_word || !boxable(other) || *other == Val::NullishStr {
        return None;
    }
    Some(match other {
        Val::Dynamic(..) => Identity::Words,
        kind if kind.rank().is_some() => Identity::Number,
        kind if kind.string() => Identity::String,
        _ => Identity::Word,
    })
}

/// The kind a use of an object reads a dynamic word as, once its check holds (`Emitter::assume`): an object of its
/// classes; `None` for any other kind, or a word that holds no object.
pub(super) fn as_objects(kind: &Val) -> Option<Val> {
    let Val::Dynamic(classes, _) = kind else {
        return None;
    };
    Some(match classes.get()[..] {
        [] => return None,
        [class] => Val::Object(class),
        _ => Val::Union(*classes, false),
    })
}

/// The kind a use of an array reads a dynamic word as, once its check holds: the array literal of its one site, or one
/// of its sites' arrays.
pub(super) fn as_array(kind: &Val) -> Option<Val> {
    let Val::Dynamic(_, sites) = kind else {
        return None;
    };
    match sites.get()[..] {
        [] => None,
        [(function, pc)] => Some(Val::Array(function, pc)),
        _ => Some(Val::Arrays(*sites)),
    }
}

/// The registers a use of one kind reads dynamic words from, and the kinds it reads them as: a field read's or store's
/// base an object of its classes (its array, or a string, for a `length` no class holds), an element read's or store's base
/// its array and its key a Number, an arithmetic or relational operand a Number. The use checks each word once
/// (`Emitter::assume`), the run restarting as the engine's where it holds another kind, and the register holds that
/// kind from there on: the check proves it for every later use.
pub(super) fn assumed(
    cx: &Context<'_>,
    instruction: WideInstruction,
    state: &[Val],
) -> [Option<(usize, Val)>; 2] {
    // A check needs the run's exact fallback, which withholds the image's output until it ends (`heap::Run::assume`).
    if !cx.facts.run.fallback() {
        return [None, None];
    }
    let uses = used_as(cx, instruction, state);
    match uses.iter().any(Option::is_some) && cx.facts.run.assume() {
        true => uses,
        false => [None, None],
    }
}

/// The registers `assumed` checks, before the fallback that lets it check them.
fn used_as(
    cx: &Context<'_>,
    instruction: WideInstruction,
    state: &[Val],
) -> [Option<(usize, Val)>; 2] {
    let dynamic = |operand: Operand| {
        let register = usize::from(operand.register_index()?);
        matches!(state.get(register), Some(Val::Dynamic(..))).then_some(register)
    };
    if is_get_index_opcode(instruction) || is_set_index_opcode(instruction) {
        let access = Operation::<u64, ()>::of(instruction);
        let base = access
            .as_ref()
            .and_then(Operation::element_base)
            .and_then(|register| dynamic(Operand::register(register)))
            .and_then(|at| Some((at, as_array(&state[at])?)));
        let key = access.as_ref().and_then(Operation::element_key);
        return [base, key.and_then(dynamic).map(|at| (at, Val::Number))];
    }
    if instruction.op().traits().has(Traits::OWN_FIELD_WRITE) {
        let object = super::heap::written_object(instruction).and_then(|object| {
            let at = dynamic(Operand::register(object))?;
            Some((at, as_objects(&state[at])?))
        });
        return [object, None];
    }
    if let Some(FieldLookup::Atom { atom, base, .. }) =
        super::heap::field_lookup_if_role(instruction)
    {
        return [field_base(cx, atom, base.register_index(), state), None];
    }
    if !super::register_emit::binary_operator_of(instruction).is_some_and(numeric_operator) {
        return [None, None];
    }
    let [left, right] = [instruction.operand_b(), instruction.operand_c()].map(dynamic);
    [left, right.filter(|at| Some(*at) != left)].map(|at| at.map(|at| (at, Val::Number)))
}

/// The kind a field read of atom `atom` reads the dynamic word in register `register` as (`assumed`).
fn field_base(
    cx: &Context<'_>,
    atom: u32,
    register: Option<u16>,
    state: &[Val],
) -> Option<(usize, Val)> {
    let register = usize::from(register?);
    let kind = state.get(register)?;
    let Val::Dynamic(classes, sites) = kind else {
        return None;
    };
    let by_class = classes
        .get()
        .iter()
        .any(|class| cx.facts.field(*class, atom).is_some());
    let length = cx.program.atoms.get(atom as usize) == Some("length") && !by_class;
    Some((
        register,
        match (length, as_array(kind)) {
            (true, Some(array)) => array,
            (true, None) if sites.get().is_empty() => Val::Str,
            (true, None) => return None,
            // A method of `Number.prototype` the program did not shadow on `String.prototype`, read from a word that holds
            // a primitive: its Number's (a string or a boolean restarts).
            (false, _) if kind.primitive_word() => {
                let name = cx.program.atoms.get(atom as usize)?;
                let shadowed = super::ops::string_method(cx, &Val::Str, atom).is_some();
                (super::ops::number_method(name).is_some() && !shadowed).then_some(Val::Number)?
            }
            (false, _) => as_objects(kind)?,
        },
    ))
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

/// The tag of the address a dynamic word holds a value of the pointer kind `kind` by: an array's, a string value's,
/// an object's.
pub(super) fn tag(kind: &Val) -> i64 {
    match kind {
        Val::Array(..) | Val::Arrays(_) => word::ARRAY_TAG,
        kind if kind.string() => word::STRING_TAG,
        _ => word::OBJECT_TAG,
    }
}
