//! Element access and text units of the residual compiler: the kinds an element read or a text read answers.
use super::*;

/// The value a global name reads: a host object the residual holds, or, for a name no binding of the realm holds
/// (`kinds::unbound`), `undefined` under `typeof` and the ReferenceError its read raises otherwise.
pub(in crate::aot::residual) fn load_name(
    cx: &Context<'_>,
    instruction: WideInstruction,
) -> Result<Val, String> {
    let atom = instruction.atom_index();
    let name = cx.program.atoms.get(atom as usize);
    let realm = Realm::of(cx.program);
    match name.and_then(|name| realm.name(name)) {
        Some(value) => Ok(value),
        None if cx.facts.run.unbound(atom) && instruction.op().loads_name_for_typeof() => {
            Ok(Val::Undefined)
        }
        None if cx.facts.run.unbound(atom) => Ok(Val::Failure),
        None => Err(format!("the global {name:?}")),
    }
}

/// Whether a cut `cut` of a run-time string between `start` and `end` (one bound or none) is `substring`'s between
/// int32-narrowed bounds: a `slice` is where its only bound is an int32 at least 0.
pub(in crate::aot::residual) fn cuts_alike(cut: Cut, start: &Val, end: &[Val]) -> bool {
    match cut {
        Cut::Substring => {
            end.len() <= 1 && narrows_to_int32(start) && end.iter().all(narrows_to_int32)
        }
        Cut::Slice => end.is_empty() && start.range().is_some_and(|range| range.min >= 0),
    }
}

/// Whether a value of kind `kind` serves as a string's unit or its index: an int32, or a Number whose read checks it
/// holds one (`Emitter::int32_or_restart`).
pub(in crate::aot::residual) fn narrows_to_int32(kind: &Val) -> bool {
    matches!(kind.rank(), Some(RANK_INT32 | RANK_NUMBER))
}

/// `charCodeAt` of the Static `text` at an index of kind `index` (`None`: 0): the unit there, Static, at an index the
/// build holds; at an int32 index within the text, an int32 among its units; at any other int32 one, a Number (NaN
/// past either end).
pub(in crate::aot::residual) fn text_unit(text: &str, index: Option<&Val>) -> Result<Val, String> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let range = match index {
        None => IntRange::singleton(0),
        Some(kind) if kind.rank() == Some(RANK_INT32) => kind.range().unwrap_or(IntRange::FULL),
        Some(kind) => return Err(format!("charCodeAt of {text:?} at {kind:?}")),
    };
    let within = usize::try_from(range.min)
        .ok()
        .zip(usize::try_from(range.max).ok())
        .filter(|(_, max)| *max < units.len());
    Ok(match within {
        Some((min, max)) => {
            let held = &units[min..=max];
            let (low, high) = (held.iter().min(), held.iter().max());
            low.zip(high)
                .and_then(|(low, high)| IntRange::bounds(i64::from(*low), i64::from(*high)))
                .map_or(Val::Number, Val::Int)
        }
        None => Val::Number,
    })
}

/// `charAt` of the Static `text` at an index of kind `index` (`None`: 0): the one-unit text there (`""` past either
/// end), Static, at an index the build holds; at any other int32 index of an ASCII text, a string value.
pub(in crate::aot::residual) fn text_char(text: &str, index: Option<&Val>) -> Result<Val, String> {
    let range = match index {
        None => IntRange::singleton(0),
        Some(kind) if kind.rank() == Some(RANK_INT32) => kind.range().unwrap_or(IntRange::FULL),
        Some(kind) => return Err(format!("charAt of {text:?} at {kind:?}")),
    };
    if range.min != range.max {
        return text
            .is_ascii()
            .then_some(Val::Str)
            .ok_or_else(|| format!("charAt of {text:?} at {range:?}"));
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    match usize::try_from(range.min).ok().and_then(|at| units.get(at)) {
        None => Ok(Val::Text("".into())),
        Some(unit) => String::from_utf16(&[*unit])
            .map(|unit| Val::Text(unit.as_str().into()))
            .map_err(|_| format!("charAt of {text:?} at a lone surrogate")),
    }
}

/// The value an indexed read reads: the field a key the key rule names a property of names (`keyed`), `nil` until its
/// first store, else the element the key names (`indexed_element`).
pub(in crate::aot::residual) fn element(
    cx: &Context<'_>,
    pc: usize,
    state: &[Val],
    rels: &LeTable,
    instruction: WideInstruction,
) -> Result<Val, String> {
    let base = operand(cx, state, instruction.operand_b())?;
    match keyed(cx.program, &operand(cx, state, instruction.operand_c())?)? {
        Keyed::Named(atom) => super::super::heap::load_field(cx, &base, atom),
        Keyed::Unsolved => Ok(Val::Unset),
        Keyed::Element => indexed_element(cx, (pc, state), rels, instruction, base),
        Keyed::Valued => match (base, operand(cx, state, instruction.operand_c())?) {
            (Val::Argv, key) if Realm::of(cx.program).reads_argument(&key) => Ok(Val::Argument),
            (Val::Unset, _) => Ok(Val::Unset),
            (base, key) => Err(format!("a table entry of {base:?} at {key:?}")),
        },
    }
}

/// The holder (`holder`) of the array the element read `instruction` indexes, where a register holds it.
pub(in crate::aot::residual) fn element_holder(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
) -> Option<u16> {
    let array = Operation::<u64, ()>::of(instruction)?.element_base()?;
    Some(holder(cx, pc, array))
}

/// The element of an array literal, a union of arrays or `process.argv` that the key of the read names.
fn indexed_element(
    cx: &Context<'_>,
    (pc, state): (usize, &[Val]),
    rels: &LeTable,
    instruction: WideInstruction,
    base: Val,
) -> Result<Val, String> {
    // A `Below` index proves the read in bounds only of its own array (`bounded`); of any other it is the int32 it is.
    let key = super::super::kinds::index_kind(operand(cx, state, instruction.operand_c())?);
    if let Val::Arrays(sites) = &base {
        return union_element(cx, &sites.get(), key);
    }
    // An index the relations bound below the literal's length reads one of its values, as a `Below` index does.
    let holder = element_holder(cx, pc, instruction);
    let bounded = match (&base, holder, instruction.operand_c().register_index()) {
        (Val::Array(function, site_pc), Some(holder), Some(key)) => trails::in_bounds(
            state,
            rels,
            key,
            Bound {
                site: (*function, *site_pc),
                holder,
            },
        ),
        _ => false,
    };
    match (base, key) {
        (Val::Array(function, pc), _) if bounded => Ok(cx.facts.values((function, pc))),
        (Val::Argv, index) if Realm::of(cx.program).reads_argument(&index) => Ok(Val::Argument),
        (Val::Array(function, pc), key) => {
            array_element(cx, state, instruction, (function, pc), key)
        }
        // A base no round has solved yet (a field a construction this round has not published) reads nothing so far.
        (Val::Unset, _) => Ok(Val::Unset),
        (base, index) => Err(format!("an element of {base:?} at {index:?}")),
    }
}

/// The element of the literal at `site` that `key` names: the elements a growing array reads at a key no comparison
/// bounded, the masked or fixed elements of a literal, or `undefined` past its length.
fn array_element(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
    site: (u32, u32),
    key: Val,
) -> Result<Val, String> {
    match key {
        // A growing array's index must be one a comparison bounded below its length (`Val::Below`).
        // A growing array at a key no comparison bounded below its length: one of its values where the key names
        // one, else `undefined` (`Emitter::unbounded_element_plan` tests it against the length word).
        Val::Int(_) | Val::Number | Val::Real(..) | Val::Integer(_)
            if cx.facts.grown(site).is_some() =>
        {
            Ok(or_undefined(cx, cx.facts.values(site)))
        }
        // An int32 in the literal's bounds, or absent (`undefined`, `null`: no element's name), reads one of the
        // elements it may name, or `undefined` (`Val::Optional`).
        Val::Optional(range, _) if cx.facts.grown(site).is_none() => Ok(or_undefined(
            cx,
            super::super::union::masked_element(cx, site, masked(range)?)?,
        )),
        // An array of no element yet, which a later round may find a push grows: nothing so far.
        Val::Int(_) if cx.facts.element(site, 0).is_none() => Ok(Val::Unset),
        Val::Int(range) => int_key_element(cx, state, instruction, site, range),
        // A Number key names an element where it is an integer inside the literal, else no element: `undefined`
        // (`Emitter::unbounded_element_plan` tests both).
        Val::Number | Val::Real(..) | Val::Integer(_) if cx.facts.grown(site).is_none() => {
            Ok(or_undefined(cx, cx.facts.values(site)))
        }
        Val::Unset => Ok(Val::Unset),
        index => Err(format!(
            "an element of {:?} at {index:?}",
            Val::Array(site.0, site.1)
        )),
    }
}

/// `kind`, or `undefined`: a read that may find no element.
fn or_undefined(cx: &Context<'_>, kind: Val) -> Val {
    kind.join(&Val::Undefined, &cx.facts.run.lattice)
}

/// The element of the literal at `site` that an int32 key in `range` names: the fixed element where the key is
/// fixed, a masked one where the range masks inside the literal, else the join of those it may read.
fn int_key_element(
    cx: &Context<'_>,
    state: &[Val],
    instruction: WideInstruction,
    site: (u32, u32),
    range: IntRange,
) -> Result<Val, String> {
    // A key the kinds fix names its element.
    match fixed_index(cx, state, instruction.operand_c(), site) {
        Some(index) => Ok(cx.facts.element(site, index).cloned().unwrap_or(Val::Unset)),
        None if masked_within(cx, site, range) => {
            super::super::union::masked_element(cx, site, masked(range)?)
        }
        // A key no fact bounds into the literal reads one of its elements where it lies inside, and `undefined` past
        // it (`Emitter::unbounded_element_plan` tests it against the length).
        None => Ok(or_undefined(cx, cx.facts.values(site))),
    }
}

/// Whether a key in `range` masked into a power of two stays inside the literal at `site` (`union::masked_element`).
pub(in crate::aot::residual) fn masked_within(
    cx: &Context<'_>,
    site: (u32, u32),
    range: IntRange,
) -> bool {
    let length = super::super::heap::literal_length(cx.bodies, cx.facts, site).unwrap_or(0);
    masked(range).is_ok_and(|mask| (mask as usize) < length)
}

/// The index a key operand holds where the build fixes it: the one int32 its kind holds where it is read, inside the
/// literal at `site`, so an element read at it needs no bounds test.
pub(in crate::aot::residual) fn fixed_index(
    cx: &Context<'_>,
    state: &[Val],
    key: Operand,
    site: (u32, u32),
) -> Option<usize> {
    let Ok(Val::Int(range)) = operand(cx, state, key) else {
        return None;
    };
    let index = usize::try_from(range.min)
        .ok()
        .filter(|_| range.min == range.max)?;
    (index < super::super::heap::literal_length(cx.bodies, cx.facts, site)?).then_some(index)
}

/// The largest index a range of indices reaches, where none is negative.
pub(in crate::aot::residual) fn masked(range: IntRange) -> Result<u32, String> {
    match range.min >= 0 {
        true => u32::try_from(range.max).map_err(|error| error.to_string()),
        false => Err("an element at an index the build does not know".into()),
    }
}
