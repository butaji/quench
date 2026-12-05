//! The value of an element read: an array literal's, a growing array's, a union's, and `process.argv`'s.
use super::homes::holder;
use super::*;

/// The element a numeric index reads, of an array literal, a growing array, a union of arrays, or `process.argv`.
pub(super) fn element(
    cx: &Context<'_>,
    pc: usize,
    state: &[Val],
    rels: &LeTable,
    instruction: WideInstruction,
) -> Result<Val, String> {
    let base = operand(cx, state, instruction.operand_b())?;
    // A `Below` index proves the read in bounds only of its own array (`bounded`); of any other it is the int32 it is.
    let key = kinds::index_kind(operand(cx, state, instruction.operand_c())?);
    if let Val::Arrays(sites) = &base {
        return union_element(cx, sites, key);
    }
    // An index the relations bound below the literal's length reads one of its values, as a `Below` index does.
    let bounded = index_bounded(cx, pc, state, rels, instruction, &base);
    match (base, key) {
        (Val::Array(function, site_pc), key) => array_element(
            cx,
            (function, site_pc),
            key,
            bounded,
            instruction.operand_c(),
        ),
        (Val::Argv, index) if index.rank().is_some() => Ok(Val::Argument),
        (Val::Unset, _) => Ok(Val::Unset),
        (base, index) => Err(format!("an element of {base:?} at {index:?}")),
    }
}

/// The element of array `site` at `key`: a key the relations bound below the length reads one of its values; a growing
/// array (one a push or pop grows) reads `grown_element`; an array literal `literal_element`.
fn array_element(
    cx: &Context<'_>,
    site: (u32, u32),
    key: Val,
    bounded: bool,
    index: Operand,
) -> Result<Val, String> {
    if bounded {
        Ok(cx.facts.values(site))
    } else if cx.facts.grown(site).is_some() {
        grown_element(cx, site, key)
    } else {
        literal_element(cx, site, key, index)
    }
}

/// An element of a growing array at a key: one of its values where the key names one (an int32 or a Number), else
/// `undefined` (`Emitter::unbounded_element_plan` tests it against the length word); `Unset` where the key is unsolved.
fn grown_element(cx: &Context<'_>, site: (u32, u32), key: Val) -> Result<Val, String> {
    match key {
        Val::Int(_) | Val::Number | Val::Real(..) | Val::Integer(_) => {
            Ok(cx.facts.values(site).join(&Val::Undefined))
        }
        Val::Unset => Ok(Val::Unset),
        other => Err(format!(
            "an element of {:?} at {other:?}",
            Val::Array(site.0, site.1)
        )),
    }
}

/// An element of an array literal no push grows, at a key: the literal's element at an index the build fixes or bounds,
/// `undefined` past its length (`Emitter::unbounded_element_plan`), and nothing where no element is yet.
fn literal_element(
    cx: &Context<'_>,
    site: (u32, u32),
    key: Val,
    index: Operand,
) -> Result<Val, String> {
    match key {
        // An int32 in the literal's bounds, or absent (`undefined`, `null`: no element's name), reads one of the
        // elements it may name, or `undefined` (`Val::Optional`).
        Val::Optional(range, _) => {
            Ok(union::masked_element(cx, site, masked(range)?)?.join(&Val::Undefined))
        }
        // An array of no element yet, which a later round may find a push grows: nothing so far.
        Val::Int(_) if cx.facts.element(site, 0).is_none() => Ok(Val::Unset),
        Val::Int(range) => literal_index_element(cx, site, index, range),
        // A Number key names an element where it is an integer inside the literal, else no element: `undefined`
        // (`Emitter::unbounded_element_plan` tests both).
        Val::Number | Val::Real(..) | Val::Integer(_) => {
            Ok(cx.facts.values(site).join(&Val::Undefined))
        }
        Val::Unset => Ok(Val::Unset),
        other => Err(format!(
            "an element of {:?} at {other:?}",
            Val::Array(site.0, site.1)
        )),
    }
}

/// An element of an array literal at an int32 key `range`: the element at the index the build fixes (`static_index`), else
/// one of the elements a mask keeps inside the literal (`masked_within`), else `undefined`.
fn literal_index_element(
    cx: &Context<'_>,
    site: (u32, u32),
    index: Operand,
    range: IntRange,
) -> Result<Val, String> {
    match static_index(cx, index) {
        Some(at) => Ok(cx.facts.element(site, at).cloned().unwrap_or(Val::Unset)),
        None if masked_within(cx, site, range) => union::masked_element(cx, site, masked(range)?),
        // A key no fact bounds into the literal reads one of its elements where it lies inside, and
        // `undefined` past it (`Emitter::unbounded_element_plan` tests it against the length).
        None => Ok(cx.facts.values(site).join(&Val::Undefined)),
    }
}

/// An element of a union of growing arrays: the join of their values, or `undefined`, at an int32 or Number key (its
/// records' length words test it, as `Emitter::unbounded_element_plan`). No bound a comparison proved for one member
/// holds for the others, so no key is taken as bounded.
fn union_element(cx: &Context<'_>, sites: &[(u32, u32)], key: Val) -> Result<Val, String> {
    match key {
        Val::Unset => Ok(Val::Unset),
        Val::Int(_) | Val::Number | Val::Real(..) | Val::Integer(_) => {
            let values = union::union_values(cx.facts, sites)?;
            Ok(values.join(&Val::Undefined))
        }
        other => Err(format!("an element of a union of arrays at {other:?}")),
    }
}

/// Whether a key in `range` masked into a power of two stays inside the literal at `site` (`union::masked_element`).
pub(crate) fn masked_within(cx: &Context<'_>, site: (u32, u32), range: IntRange) -> bool {
    let length = heap::literal_length(cx.bodies, cx.facts, site).unwrap_or(0);
    masked(range).is_ok_and(|mask| (mask as usize) < length)
}

/// The index a register operand holds where the build fixes it: the register's only writer in
/// the function is a constant load of a whole number (its kind, an int32 where it is read, rules
/// out the paths that skip the load), so an element read at it needs no bounds test.
// Why: finds the LoadConst writer of a register by hand to recover a static index.
// Delete by: a writes query on the staged row (staged/effects.rs) should answer the writer, not a scan of instructions here.
pub(crate) fn static_index(cx: &Context<'_>, operand: Operand) -> Option<usize> {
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
pub(crate) fn masked(range: IntRange) -> Result<u32, String> {
    match range.min >= 0 {
        true => u32::try_from(range.max).map_err(|error| error.to_string()),
        false => Err("an element at an index the build does not know".into()),
    }
}

/// Whether the relations bound the key register of the read `instruction` below the length of the literal it reads
/// (`trails::in_bounds`).
fn index_bounded(
    cx: &Context<'_>,
    pc: usize,
    state: &[Val],
    rels: &LeTable,
    instruction: WideInstruction,
    base: &Val,
) -> bool {
    match (base, instruction.operand_c().register_index()) {
        (Val::Array(function, site_pc), Some(key)) => trails::in_bounds(
            state,
            rels,
            key,
            Bound {
                site: (*function, *site_pc),
                holder: holder(cx, pc, instruction.register_b()),
            },
        ),
        _ => false,
    }
}
