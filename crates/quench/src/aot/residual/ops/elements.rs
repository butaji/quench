//! Element reads: an index into a literal or a growing array, or a union of them (`element`), and the index a literal
//! reads at (`static_index`).
use super::*;

/// An element of a union of growing arrays: the join of their values, or `undefined`, at an int32 or Number key (its
/// records' length words test it, as `Emitter::unbounded_element_plan`). No bound a comparison proved for one member
/// holds for the others, so no key is taken as bounded.
fn union_element(cx: &Context<'_>, sites: &[(u32, u32)], key: Val) -> Result<Val, String> {
    match key {
        Val::Unset => Ok(Val::Unset),
        Val::Int(_) | Val::Number | Val::Real(..) | Val::Integer(_) => {
            let values = super::union::union_values(cx.facts, sites)?;
            Ok(values.join(&Val::Undefined))
        }
        other => Err(format!("an element of a union of arrays at {other:?}")),
    }
}
/// The element an index read `instruction` names: a union's, `process.argv`'s, or an array literal's (`array_element`).
pub(super) fn element(
    cx: &Context<'_>,
    pc: usize,
    state: &[Val],
    rels: &LeTable,
    instruction: WideInstruction,
) -> Result<Val, String> {
    let base = operand(cx, state, instruction.operand_b())?;
    // A `Below` index proves the read in bounds only of its own array (`bounded`); of any other it is the int32 it is.
    let key = super::kinds::index_kind(operand(cx, state, instruction.operand_c())?);
    if let Val::Arrays(sites) = &base {
        return union_element(cx, &sites.get(), key);
    }
    // An index the relations bound below the literal's length reads one of its values, as a `Below` index does.
    let array = instruction.register_b();
    let bounded = match (&base, instruction.operand_c().register_index()) {
        (Val::Array(function, site_pc), Some(key)) => trails::in_bounds(
            state,
            rels,
            key,
            Bound {
                site: (*function, *site_pc),
                holder: holder(cx, pc, array),
            },
        ),
        _ => false,
    };
    match (base, key) {
        (Val::Array(function, pc), _) if bounded => Ok(cx.facts.values((function, pc))),
        (Val::Argv, index) if index.rank().is_some() => Ok(Val::Argument),
        (Val::Array(function, site_pc), key) => {
            array_element(cx, (function, site_pc), key, instruction.operand_c())
        }
        (Val::Unset, _) => Ok(Val::Unset),
        (base, index) => Err(format!("an element of {base:?} at {index:?}")),
    }
}

/// The element of the literal or growing array at `site` a key of kind `key` reads. A growing array at a key no
/// comparison bounded below its length: one of its values where the key names one, else `undefined`
/// (`Emitter::unbounded_element_plan` tests it against the length word). An int32 in the literal's bounds, or absent
/// (`undefined`, `null`: no element's name), reads one of the elements it may name, or `undefined` (`Val::Optional`).
fn array_element(
    cx: &Context<'_>,
    site: (u32, u32),
    key: Val,
    operand_c: Operand,
) -> Result<Val, String> {
    match key {
        Val::Int(_) | Val::Number | Val::Real(..) | Val::Integer(_)
            if cx.facts.grown(site).is_some() =>
        {
            Ok(cx.facts.values(site).join(&Val::Undefined))
        }
        Val::Optional(range, _) if cx.facts.grown(site).is_none() => {
            Ok(super::union::masked_element(cx, site, masked(range)?)?.join(&Val::Undefined))
        }
        // An array of no element yet, which a later round may find a push grows: nothing so far.
        Val::Int(_) if cx.facts.element(site, 0).is_none() => Ok(Val::Unset),
        Val::Int(range) => int_element(cx, site, range, operand_c),
        // A Number key names an element where it is an integer inside the literal, else no element: `undefined`
        // (`Emitter::unbounded_element_plan` tests both).
        Val::Number | Val::Real(..) | Val::Integer(_) if cx.facts.grown(site).is_none() => {
            Ok(cx.facts.values(site).join(&Val::Undefined))
        }
        Val::Unset => Ok(Val::Unset),
        key => Err(format!(
            "an element of {:?} at {key:?}",
            Val::Array(site.0, site.1)
        )),
    }
}

/// The element of the literal at `site` an int32 key `range` reads: the one the key names where the kinds fix it, else
/// the masked read of the elements it may name, else the join of all its values.
fn int_element(
    cx: &Context<'_>,
    site: (u32, u32),
    range: IntRange,
    operand_c: Operand,
) -> Result<Val, String> {
    // A key the kinds fix names its element; one the build holds whole loads nothing (`element_plan`), but a
    // hole's `undefined`, which the masked read joins with the int32s beside it (`Val::Optional`).
    let fixed = (range.min == range.max)
        .then(|| cx.facts.element(site, usize::try_from(range.min).ok()?))
        .flatten();
    match static_index(cx, operand_c) {
        None if fixed.is_some_and(|element| element.whole() && *element != Val::Undefined) => {
            Ok(fixed.cloned().unwrap_or(Val::Unset))
        }
        Some(index) => Ok(cx.facts.element(site, index).cloned().unwrap_or(Val::Unset)),
        None if masked_within(cx, site, range) => {
            super::union::masked_element(cx, site, masked(range)?)
        }
        // A key no fact bounds into the literal reads one of its elements where it lies inside, and
        // `undefined` past it (`Emitter::unbounded_element_plan` tests it against the length).
        None => Ok(cx.facts.values(site).join(&Val::Undefined)),
    }
}

/// Whether a key in `range` masked into a power of two stays inside the literal at `site` (`union::masked_element`).
pub(in crate::aot::residual) fn masked_within(
    cx: &Context<'_>,
    site: (u32, u32),
    range: IntRange,
) -> bool {
    let length = super::heap::literal_length(cx.bodies, cx.facts, site).unwrap_or(0);
    masked(range).is_ok_and(|mask| (mask as usize) < length)
}

/// The index a register operand holds where the build fixes it: the register's only writer in
/// the function is a constant load of a whole number (its kind, an int32 where it is read, rules
/// out the paths that skip the load), so an element read at it needs no bounds test.
// Why: finds the LoadConst writer of a register by hand to recover a static index.
// Delete by: a writes query on the staged row (staged/effects.rs) should answer the writer, not a scan of instructions here.
pub(in crate::aot::residual) fn static_index(cx: &Context<'_>, operand: Operand) -> Option<usize> {
    let register = operand.register_index()?;
    let mut writers = cx
        .bodies
        .code(cx.function)
        .iter()
        .copied()
        .filter(|instruction| {
            instruction
                .written_registers()
                .any(|written| written == register)
        });
    let (writer, None) = (writers.next()?, writers.next()) else {
        return None;
    };
    match (
        is_load_const_opcode(writer),
        cx.program.constants.get(writer.constant_index()),
    ) {
        (true, Some(quench_runtime::bytecode::Constant::Number(number)))
            if *number >= 0.0 && *number == number.trunc() =>
        {
            Some(*number as usize)
        }
        _ => None,
    }
}

/// The largest index a range of indices reaches, where none is negative.
pub(in crate::aot::residual) fn masked(range: IntRange) -> Result<u32, String> {
    match range.min >= 0 {
        true => u32::try_from(range.max).map_err(|error| error.to_string()),
        false => Err("an element at an index the build does not know".into()),
    }
}
