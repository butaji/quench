//! The elements of array literals on the heap: a `DefineArrayElement`, a constant array's elements, an indexed store
//! into an array, and the count of words a literal's record takes.
use super::super::bodies::Bodies;
use super::super::kinds::{self, Bound, Context, Val, register};
use super::super::ops;
use super::super::trails::{self, LeTable};
use super::super::union;
use super::facts::Facts;
use quench_runtime::bytecode::WideInstruction;

/// Joins a `DefineArrayElement`'s value into its array literal's element.
pub(in crate::aot::residual) fn define_element(
    state: &[Val],
    instruction: WideInstruction,
    facts: &mut Facts,
) -> Result<(), String> {
    let value = register(state, instruction.register_a())?;
    if matches!(value, Val::Method(_)) {
        return Err("an element of a union's method".into());
    }
    let Val::Array(function, pc) = register(state, instruction.register_b())? else {
        return Err("an element of no array literal".into());
    };
    if facts.grown((function, pc)).is_some() {
        return Err("an element of an array literal a push grows".into());
    }
    let index = instruction.imm() as usize;
    let elements = facts.elements_of((function, pc));
    if elements.len() <= index {
        elements.resize(index + 1, Val::Unset);
    }
    elements[index] = elements[index].join(&value);
    Ok(())
}

/// Joins a `SetIndex`'s value into each element of its array literal the key may name: the key's fact bounds it
/// into the literal (an int32 range at or above 0 whose largest is below the literal's length, or an index a
/// comparison bounded below its length), so the store replaces a present element and never adds one.
pub(in crate::aot::residual) fn store_element(
    cx: &Context<'_>,
    (pc, state): (usize, &[Val]),
    rels: &LeTable,
    instruction: WideInstruction,
    facts: &mut Facts,
) -> Result<(), String> {
    let value = register(state, instruction.register_a())?;
    if matches!(value, Val::Method(_)) {
        return Err("an element store of a union's method".into());
    }
    let (site, shared) = match register(state, instruction.register_b())? {
        Val::Array(function, pc) => ((function, pc), false),
        Val::Arrays(sites) => (union::union_site(facts, &sites)?, true),
        // A base no round has solved yet stores nothing so far.
        Val::Unset => return Ok(()),
        other => return Err(format!("an element store into {other:?}")),
    };
    let array = Bound {
        site,
        holder: ops::holder(cx, pc, instruction.register_b()),
    };
    // A store into a growing array (or a literal of no elements, which a store grows as a push does) joins its value
    // into the array's values; at a key no comparison bounded below its length, it may land past the end, whose edge
    // grows the array with holes (`Edge::ArrayReserve`), each `undefined`.
    let empty = facts.element(site, 0).is_none() && !facts.sized.iter().any(|(at, _)| *at == site);
    if facts.grown(site).is_some() || empty {
        return store_grown_element(state, rels, instruction, facts, (array, shared), value);
    }
    store_literal_element(cx, state, rels, instruction, facts, array, value)
}

/// A store into a growing array: the value joins the array's values, and a key past its end grows it with one hole,
/// `undefined`, before the value (`store_element`).
fn store_grown_element(
    state: &[Val],
    rels: &LeTable,
    instruction: WideInstruction,
    facts: &mut Facts,
    (array, shared): (Bound, bool),
    value: Val,
) -> Result<(), String> {
    let key = instruction.register_c();
    let past = match register(state, key)? {
        Val::Unset => return Ok(()),
        _ if !shared && trails::in_bounds(state, rels, key, array) => false,
        Val::Int(range) | Val::Integer(range) if range.min >= 0 => true,
        other => {
            return Err(format!(
                "an element store into a growing array at {other:?}"
            ));
        }
    };
    let value = grown_value(value, past)?;
    facts.push(array.site, &value);
    if past {
        facts.push(array.site, &Val::Undefined);
    }
    Ok(())
}

/// The kind a store into a growing array joins: a text is `Str`, and a store past the end must be a number or a
/// pointer, which joins the holes it grows with (`undefined`), so its values are a `NumberOptional`.
fn grown_value(value: Val, past: bool) -> Result<Val, String> {
    let value = if value.string() || value.held_bytes() {
        Val::Str
    } else {
        value
    };
    if past && !(value.is_pointer() || value == Val::Unset || value.numeric_or_undefined()) {
        return Err(format!("a store of {value:?} past a growing array's end"));
    }
    if !value.numeric_or_undefined() && !value.is_pointer() && value != Val::Unset {
        return Err(format!(
            "an element store of {value:?} into a growing array"
        ));
    }
    Ok(value)
}

/// A store into a literal's elements at a key the build bounds into the literal: each element the key may name joins
/// the value, so the store replaces a present element (`store_element`).
fn store_literal_element(
    cx: &Context<'_>,
    state: &[Val],
    rels: &LeTable,
    instruction: WideInstruction,
    facts: &mut Facts,
    array: Bound,
    value: Val,
) -> Result<(), String> {
    let site = array.site;
    // This round's facts: a `new Array(n)` the same round constructs is already sized there.
    let length =
        literal_length(cx.bodies, facts, site).ok_or("an element store into no literal")?;
    let Some((low, high)) = key_span(state, rels, instruction.register_c(), array, length)? else {
        return Ok(());
    };
    if !facts.stored.contains(&site) {
        facts.stored.push(site);
    }
    let elements = facts.elements_of(site);
    if elements.len() < length {
        elements.resize(length, Val::Unset);
    }
    for element in &mut elements[low..=high] {
        *element = element.join(&value);
    }
    Ok(())
}

/// The span of a literal of `length` elements a store at `key` may name, inclusive; `None` where the key is not known yet.
fn key_span(
    state: &[Val],
    rels: &LeTable,
    key: u16,
    array: Bound,
    length: usize,
) -> Result<Option<(usize, usize)>, String> {
    let span = match register(state, key)? {
        Val::Unset => return Ok(None),
        kind if trails::in_bounds(state, rels, key, array) => {
            let range = kind.range().ok_or("a bounded index of no range")?;
            (range.min.max(0) as usize, length.saturating_sub(1))
        }
        Val::Int(range) if range.min >= 0 && (range.max as i64) < length as i64 => {
            (range.min as usize, range.max as usize)
        }
        other => {
            return Err(format!(
                "an element store at {other:?}, not bounded into its literal"
            ));
        }
    };
    Ok(Some(span))
}

/// Joins the elements of the constant array `MakeConstArray` builds at `pc` into its site's elements: element `index`
/// is the kind of program constant `constant + index` (`kinds::constant`), a boolean as its byte. A push-grown array
/// keeps no literal's elements, as `define_element` refuses.
pub(in crate::aot::residual) fn define_constants(
    cx: &Context<'_>,
    pc: usize,
    (constant, count): (u32, u16),
    facts: &mut Facts,
) -> Result<(), String> {
    let site = (cx.function, pc as u32);
    if facts.grown(site).is_some() {
        return Err("an element of an array literal a push grows".into());
    }
    let count = usize::from(count);
    let elements = facts.elements_of(site);
    if elements.len() < count {
        elements.resize(count, Val::Unset);
    }
    for (index, element) in elements.iter_mut().take(count).enumerate() {
        let kind = match kinds::constant(cx.program, constant as usize + index) {
            Val::Bool(_) => Val::Boolean,
            kind => kind,
        };
        *element = element.join(&kind);
    }
    Ok(())
}

/// The count of words of the array literal or construction at `site`: a literal's elements, `new Array()`'s none,
/// `new Array(n)`'s `n` holes (`Facts::sized`).
pub(in crate::aot::residual) fn literal_length(
    bodies: &Bodies,
    facts: &Facts,
    site: (u32, u32),
) -> Option<usize> {
    if let Some((_, length)) = facts.sized.iter().find(|(at, _)| *at == site) {
        return Some(*length);
    }
    let built = bodies.code(site.0).get(site.1 as usize)?;
    if built.op().immediate_layout()
        == quench_runtime::bytecode::ImmediateLayout::ConstructCountAndFlags
    {
        return Some(0);
    }
    match quench_runtime::staged::Allocation::decode(*built, &[])? {
        (_, quench_runtime::staged::Allocation::Array { length, .. }) => Some(length as usize),
        (_, quench_runtime::staged::Allocation::ConstArray { count, .. }) => {
            Some(usize::from(count))
        }
        _ => None,
    }
}
