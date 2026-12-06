//! The elements of the heap's array literals and growing arrays (`Facts::arrays`, `grown`, `sized`,
//! `stored`): what a definition, a store or a constant array joins into an element, and the words a
//! literal of a known length takes.
use super::*;

impl Facts {
    /// Joins `value` into the values the array literal at `site` grows by.
    pub(in crate::aot::residual) fn push(&mut self, site: (u32, u32), value: &Val) {
        match self.grown.iter_mut().find(|(at, _)| *at == site) {
            Some((_, kind)) => *kind = kind.join(value),
            None => self.grown.push((site, value.clone())),
        }
    }

    /// The kind of every value the array literal at `site` grows by, where a `push` grows it.
    pub(in crate::aot::residual) fn grown(&self, site: (u32, u32)) -> Option<&Val> {
        super::reuse::note(|reads| reads.array(site));
        self.grown
            .iter()
            .find(|(at, _)| *at == site)
            .map(|(_, kind)| kind)
    }

    /// Sets the kind of every value the growing array at `site` holds (`union::link_arrays`).
    pub(in crate::aot::residual) fn set_grown(&mut self, site: (u32, u32), kind: &Val) {
        if let Some((_, value)) = self.grown.iter_mut().find(|(at, _)| *at == site) {
            *value = kind.clone();
        }
    }

    /// The kind of every value of the array literal at `site`: those a push grows it by, or its elements joined.
    pub(in crate::aot::residual) fn values(&self, site: (u32, u32)) -> Val {
        super::reuse::note(|reads| reads.array(site));
        match self.grown(site) {
            Some(kind) => kind.clone(),
            None => self.arrays.iter().find(|(at, _)| *at == site).map_or(
                Val::Unset,
                |(_, elements)| {
                    elements
                        .iter()
                        // The elements side by side, not a chain of joins: their hull, no bound widened.
                        .fold(Val::Unset, |kind, element| kind.hull(element))
                },
            ),
        }
    }

    /// The kind of element `index` of the array literal built at `site`.
    pub(in crate::aot::residual) fn element(&self, site: (u32, u32), index: usize) -> Option<&Val> {
        super::reuse::note(|reads| reads.array(site));
        self.arrays.iter().find(|(at, _)| *at == site)?.1.get(index)
    }
}

/// The elements of the array literal at `site`, its entry made where no store has reached it yet (`Facts::arrays`).
fn elements_at(facts: &mut Facts, site: (u32, u32)) -> &mut Vec<Val> {
    let at = match facts.arrays.iter().position(|(at, _)| *at == site) {
        Some(at) => at,
        None => {
            facts.arrays.push((site, Vec::new()));
            facts.arrays.len() - 1
        }
    };
    &mut facts.arrays[at].1
}

/// Records the `length` holes of `new Array(length)` at `site`, each `undefined` until a store fills it
/// (`Facts::sized`, `Facts::arrays`).
pub(super) fn sized_holes(facts: &mut Facts, site: (u32, u32), length: usize) {
    if !facts.sized.contains(&(site, length)) {
        facts.sized.push((site, length));
    }
    let elements = elements_at(facts, site);
    elements.resize(length.max(elements.len()), Val::Unset);
    for element in elements.iter_mut() {
        *element = element.join(&Val::Undefined);
    }
}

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
    let elements = elements_at(facts, (function, pc));
    if elements.len() <= index {
        elements.resize(index + 1, Val::Unset);
    }
    elements[index] = elements[index].join(&value);
    Ok(())
}

/// Joins a `SetIndex`'s value into each element of its array literal the key may name: the key's fact bounds it into the
/// literal (an int32 range at or above 0 whose largest is below the literal's length, or an index a comparison bounded
/// below its length), so the store replaces a present element and never adds one.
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
    let Some((site, shared)) = element_store_base(state, facts, instruction.register_b())? else {
        return Ok(());
    };
    let array = super::kinds::Bound {
        site,
        holder: super::ops::holder(cx, pc, instruction.register_b()),
    };
    // A store into a growing array (or a literal of no elements, which a store grows as a push does) joins its value
    // into the array's values; at a key no comparison bounded below its length, it may land past the end, whose edge
    // grows the array with holes (`Edge::ArrayReserve`), each `undefined`.
    let empty = facts.element(site, 0).is_none() && !facts.sized.iter().any(|(at, _)| *at == site);
    if facts.grown(site).is_some() || empty {
        return growing_store(state, rels, instruction, facts, (array, shared), value);
    }
    // This round's facts: a `new Array(n)` the same round constructs is already sized there.
    let length =
        literal_length(cx.bodies, facts, site).ok_or("an element store into no literal")?;
    let Some((low, high)) = literal_bounds(state, rels, instruction.register_c(), array, length)?
    else {
        return Ok(());
    };
    join_literal_elements(facts, site, length, (low, high), &value);
    Ok(())
}

/// The array an element store writes into, its site, and whether it is a union of growing arrays (`shared`); `None`
/// where its base is no round has solved yet.
fn element_store_base(
    state: &[Val],
    facts: &mut Facts,
    base: u16,
) -> Result<Option<((u32, u32), bool)>, String> {
    Ok(Some(match register(state, base)? {
        Val::Array(function, pc) => ((function, pc), false),
        Val::Arrays(sites) => (super::union::union_site(facts, &sites.get())?, true),
        // A base no round has solved yet stores nothing so far.
        Val::Unset => return Ok(None),
        other => return Err(format!("an element store into {other:?}")),
    }))
}

/// The elements a store into the literal of `length` words at `key` may write: the key's range below the literal's
/// length, or, where a comparison bounded the key into the array, the array's words from the key's bottom; `None` where
/// the key is not solved yet.
fn literal_bounds(
    state: &[Val],
    rels: &LeTable,
    key: u16,
    array: super::kinds::Bound,
    length: usize,
) -> Result<Option<(usize, usize)>, String> {
    Ok(Some(match register(state, key)? {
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
    }))
}

/// Joins an element store into a growing array (or a literal of no elements, which a store grows as a push does) into the
/// array's values, and a store past the array's end into its holes too (`literal_bounds`, `grown_value`).
fn growing_store(
    state: &[Val],
    rels: &LeTable,
    instruction: WideInstruction,
    facts: &mut Facts,
    (array, shared): (super::kinds::Bound, bool),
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

/// The kind a store of `value` joins into a growing array's values, `past` where it lands past the end (its holes join
/// too): a string is its string kind, and a number, a pointer or `undefined` is what a growing array holds.
fn grown_value(value: Val, past: bool) -> Result<Val, String> {
    let value = match value {
        value if value.string() || value.held_bytes() => Val::Str,
        value => value,
    };
    // A number past the end joins the holes it grows with, `undefined`: the values are then a `NumberOptional`.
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

/// Joins `value` into the elements `low..=high` of the literal at `site` of `length` words, which the store writes
/// (`Facts::stored`).
fn join_literal_elements(
    facts: &mut Facts,
    site: (u32, u32),
    length: usize,
    (low, high): (usize, usize),
    value: &Val,
) {
    if !facts.stored.contains(&site) {
        facts.stored.push(site);
    }
    let elements = elements_at(facts, site);
    if elements.len() < length {
        elements.resize(length, Val::Unset);
    }
    for element in &mut elements[low..=high] {
        *element = element.join(value);
    }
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
    let elements = elements_at(facts, site);
    if elements.len() < count {
        elements.resize(count, Val::Unset);
    }
    for (index, element) in elements.iter_mut().take(count).enumerate() {
        let kind = match super::kinds::constant(cx.program, constant as usize + index) {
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
    bodies: &super::bodies::Bodies,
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

/// Whether an indexed store writes the array literal at `site` after its definitions (`Facts::stored`).
impl Facts {
    pub(in crate::aot::residual) fn stored(&self, site: (u32, u32)) -> bool {
        self.stored.contains(&site)
    }

    /// Whether every array the literal at `site` builds is one value: no store, push or pop changes its words after
    /// its definitions, and no comparison reads its identity. One read-only record is then each of them
    /// (`Emitter::constant_array`): the program cannot tell it from a copy per evaluation.
    pub(in crate::aot::residual) fn shared(&self, site: (u32, u32)) -> bool {
        !self.stored(site)
            && self.grown(site).is_none()
            && !self.popped.contains(&site)
            && !self.compared.contains(&site)
    }
}
