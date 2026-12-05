//! What a comparison or a truthiness test tells the heap about the values it reads: the identities a comparison
//! observes, the pointer comparisons a residual keeps, and the narrowed kinds each edge of a branch leaves.
use super::super::kinds::{self, Context, Val, register};
use super::super::ops;
use super::facts::Facts;
use oxc_ast::ast::BinaryOperator as B;
use quench_runtime::bytecode::{Operand, Traits, WideInstruction};
use std::borrow::Cow;

/// Records each array literal whose identity the binary operator (or the branch on one) `instruction` reads
/// (`Facts::compared`).
pub(in crate::aot::residual) fn observe_identity(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
    facts: &mut Facts,
) -> Result<(), String> {
    if !quench_runtime::staged::meaning_residual::is_binary_opcode(instruction)
        && !quench_runtime::staged::meaning::is_jump_binary_false(instruction)
    {
        return Ok(());
    }
    for operand in [instruction.operand_b(), instruction.operand_c()] {
        if let Val::Array(function, pc) = kinds::operand(cx, state, operand)? {
            if !facts.compared.contains(&(function, pc)) {
                facts.compared.push((function, pc));
            }
        }
    }
    Ok(())
}

/// The equalities a comparison of pointers keeps: an object's identity, or null.
pub(in crate::aot::residual) fn pointer_comparison(
    operator: u32,
    left: &Val,
    right: &Val,
) -> Result<u8, String> {
    let equality = [
        B::StrictEquality,
        B::StrictInequality,
        B::Equality,
        B::Inequality,
    ]
    .iter()
    .any(|op| *op as u32 == operator);
    let strict = operator == B::StrictEquality as u32 || operator == B::StrictInequality as u32;
    let blurred = strict && blurs_absence(left, right);
    (equality && pointer_word(left) && pointer_word(right) && !blurred)
        .then_some(kinds::RANK_POINTER)
        .ok_or_else(|| format!("comparison operator {operator} of {left:?} and {right:?}"))
}

/// Whether `kind` is a word a pointer comparison compares: an object's identity, or `undefined`, whose word is
/// apart from `null`'s, which a loose equality reads as one (`register_emit::UNDEFINED_WORD`).
fn pointer_word(kind: &Val) -> bool {
    kind.is_pointer() || *kind == Val::Undefined
}

/// Whether `kind` is a closure set that may be absent: its absent word is `null`'s or `undefined`'s, both 0.
fn absent_set(kind: &Val) -> bool {
    matches!(kind, Val::Closures(_, true))
}

/// Whether `kind` may be `null` or `undefined`, or a closure set that may be absent.
fn maybe_absent(kind: &Val) -> bool {
    matches!(
        kind,
        Val::Null | Val::Undefined | Val::Nullish(_) | Val::Ref(_) | Val::Union(_, true)
    ) || absent_set(kind)
}

/// Whether a strict comparison of `left` and `right` cannot tell `null` from `undefined` apart: a closure set that
/// may be absent holds both alike, as 0, so a strict equality of it with a value that may be absent too declines.
fn blurs_absence(left: &Val, right: &Val) -> bool {
    (absent_set(left) || absent_set(right)) && maybe_absent(left) && maybe_absent(right)
}

/// `state` as the successor of `instruction` sees it, `taken` the branch where a comparison
/// jump's comparison fails: a test of a maybe-null object against null narrows it to the
/// object on the branch where it is not null, and to null on the other; `None` where the test
/// already decides that the branch is never taken (a null on its not-null branch, an object on
/// its null branch).
// Why: matches the JumpBinaryFalse opcode and reads its operator to narrow the state on a comparison.
// Delete by: a compare-jump narrowing on the staged row (staged/compare.rs) should supply the operator facts, with no opcode test here.
pub(in crate::aot::residual) fn narrowed<'s>(
    cx: &Context<'_>,
    state: &'s [Val],
    (pc, instruction): (usize, WideInstruction),
    taken: bool,
) -> Option<Cow<'s, [Val]>> {
    if instruction.op().traits().has(Traits::TRUTHINESS_JUMP) {
        return truthiness_narrowed(cx, state, (pc, instruction), taken);
    }
    if !quench_runtime::staged::meaning_residual::is_jump_binary_false_opcode(instruction) {
        return Some(Cow::Borrowed(state));
    }
    comparison_narrowed(cx, state, (pc, instruction), taken)
}

/// `state` on the edge `taken` of a truthiness branch the register's kind does not decide: a maybe-null word is an
/// address where it is truthy and `null` where not, so each edge narrows it (`Val::truth`).
fn truthiness_narrowed<'s>(
    cx: &Context<'_>,
    state: &'s [Val],
    (pc, instruction): (usize, WideInstruction),
    taken: bool,
) -> Option<Cow<'s, [Val]>> {
    // A truthiness branch the register's kind decides follows its one edge (`Val::truth`).
    let traits = instruction.op().traits();
    let kind = register(state, instruction.register_a()).ok();
    let Some(truth) = kind.as_ref().and_then(Val::truth) else {
        return Some(maybe_null_narrowed(
            cx,
            state,
            (pc, instruction),
            taken,
            kind,
        ));
    };
    if (truth == traits.has(Traits::JUMPS_ON_TRUE)) != taken {
        return None;
    }
    Some(Cow::Borrowed(state))
}

/// `state` on an edge `taken` where the truthiness of a maybe-null register (`kind`) is unknown: the register, and the
/// local it was loaded from (`ops::loaded_local`), take the kind of their truthy or `null` edge.
fn maybe_null_narrowed<'s>(
    cx: &Context<'_>,
    state: &'s [Val],
    (pc, instruction): (usize, WideInstruction),
    taken: bool,
    kind: Option<Val>,
) -> Cow<'s, [Val]> {
    let truthy = instruction.op().traits().has(Traits::JUMPS_ON_TRUE) == taken;
    let narrow = match (kind, truthy) {
        (Some(Val::Ref(_)), false) => Val::Null,
        (Some(Val::Ref(class) | Val::Nullish(Some(class))), true) => Val::Object(class),
        // A closure set that may be absent is not a closure on its falsy edge, where `undefined` may still be it.
        (Some(Val::Closures(functions, true)), true) => Val::Closures(functions, false),
        (Some(kind), _) => kind,
        (None, _) => return Cow::Borrowed(state),
    };
    let state = match ops::loaded_local(cx, pc, instruction.register_a()) {
        Some(home) => with_kind(Cow::Borrowed(state), home, narrow.clone()),
        None => Cow::Borrowed(state),
    };
    with_kind(state, usize::from(instruction.register_a()), narrow)
}

/// `state` on the edge `taken` of a comparison jump: `None` where the test decides that edge is never taken, else the
/// operands narrowed to the kinds that edge leaves them (a maybe-null object against null).
fn comparison_narrowed<'s>(
    cx: &Context<'_>,
    state: &'s [Val],
    (pc, instruction): (usize, WideInstruction),
    taken: bool,
) -> Option<Cow<'s, [Val]>> {
    let operator = instruction.binary_operator_field();
    let kind_of = |side| kinds::operand(cx, state, side).unwrap_or(Val::Top);
    let (left, right) = (
        kind_of(instruction.operand_b()),
        kind_of(instruction.operand_c()),
    );
    // A comparison the kinds decide takes its one edge: the jump is taken where the comparison is false.
    if let Some(holds) = ops::decided_comparison(operator, &left, &right) {
        return (holds != taken).then_some(Cow::Borrowed(state));
    }
    let unequal = operator == B::Inequality as u32 || operator == B::StrictInequality as u32;
    let equal = operator == B::Equality as u32 || operator == B::StrictEquality as u32;
    if !unequal && !equal {
        return Some(Cow::Borrowed(state));
    }
    let not_null = (unequal && !taken) || (equal && taken);
    // A strict test against `null` leaves `undefined` on its not-null edge (`register_emit::UNDEFINED_WORD`).
    let loose = operator == B::Equality as u32 || operator == B::Inequality as u32;
    let sides = [instruction.operand_b(), instruction.operand_c()];
    null_narrowed(
        cx,
        pc,
        Cow::Borrowed(state),
        (&sides, &[left, right]),
        (not_null, loose),
    )
}

/// `state` with each operand a `null` is compared with narrowed on the edge where it is `null` or not (`not_null`),
/// `None` where the test decides that the edge is never taken.
fn null_narrowed<'s>(
    cx: &Context<'_>,
    pc: usize,
    mut state: Cow<'s, [Val]>,
    (sides, kinds): (&[Operand; 2], &[Val; 2]),
    (not_null, loose): (bool, bool),
) -> Option<Cow<'s, [Val]>> {
    for (at, side) in sides.iter().enumerate() {
        if kinds[1 - at] != Val::Null {
            continue;
        }
        state = narrow_null_operand(cx, pc, state, side, &kinds[at], (not_null, loose))?;
    }
    Some(state)
}

/// `state` with the operand `side`, of kind `kind`, narrowed on the edge where it is `null` or not (`not_null`),
/// `None` where that edge is never taken.
fn narrow_null_operand<'s>(
    cx: &Context<'_>,
    pc: usize,
    mut state: Cow<'s, [Val]>,
    side: &Operand,
    kind: &Val,
    (not_null, loose): (bool, bool),
) -> Option<Cow<'s, [Val]>> {
    match (kind, not_null) {
        // A loose test against `null` leaves a closure set's absent word only where it holds a closure.
        (Val::Closures(functions, true), true) if loose => {
            let closures = Val::Closures(functions.clone(), false);
            let register = side.register_index()?;
            ops::set_narrowed(cx, pc, state.to_mut(), register, closures);
        }
        (Val::Null, true) | (Val::Object(_), false) => return None,
        (Val::Undefined, not_null) if not_null == loose => return None,
        (Val::Nullish(Some(class)), true) if loose => {
            state = with_kind(
                state,
                usize::from(side.register_index()?),
                Val::Object(*class),
            );
        }
        (Val::Ref(class), _) => {
            let kind = if not_null {
                Val::Object(*class)
            } else {
                Val::Null
            };
            state = with_kind(state, usize::from(side.register_index()?), kind);
        }
        _ => {}
    }
    Some(state)
}

/// `state` with `slot` holding `kind`: borrowed where it already does, else an owned copy that holds it.
fn with_kind<'s>(state: Cow<'s, [Val]>, slot: usize, kind: Val) -> Cow<'s, [Val]> {
    if state[slot] == kind {
        return state;
    }
    let mut owned = state.into_owned();
    owned[slot] = kind;
    Cow::Owned(owned)
}
