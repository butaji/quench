//! The array literals of the heap: their elements, the kinds of the values a `push` grows them by, and the stores
//! into them (`define_element`, `store_element`).
use super::super::kinds::{Bound, Context, Val, register};
use super::super::trails::{self, LeTable};
use super::*;
use quench_runtime::bytecode::{Register, WideInstruction};

impl Facts {
    /// Joins `value` into the values the array literal at `site` grows by.
    pub(in crate::aot::residual) fn push(&mut self, site: (u32, u32), value: &Val) {
        let held = self.held_elements.contains(&site);
        let value = &match value {
            Val::Integer(range) if held_integer(&self.run, *range, held) => {
                if !held {
                    self.held_elements.push(site);
                }
                Val::Int(IntRange::FULL)
            }
            value => *value,
        };
        match self.grown.iter_mut().find(|(at, _)| *at == site) {
            Some((_, kind)) => *kind = kind.join(value, &self.run.lattice),
            None => self.grown.push((site, *value)),
        }
    }

    /// The kind of every value the array literal at `site` grows by, where a `push` grows it.
    pub(in crate::aot::residual) fn grown(&self, site: (u32, u32)) -> Option<&Val> {
        super::super::reuse::note(|reads| reads.array(site));
        self.grown
            .iter()
            .find(|(at, _)| *at == site)
            .map(|(_, kind)| kind)
    }

    /// Sets the kind of every value the growing array at `site` holds (`union::link_arrays`).
    pub(in crate::aot::residual) fn set_grown(&mut self, site: (u32, u32), kind: &Val) {
        if let Some((_, value)) = self.grown.iter_mut().find(|(at, _)| *at == site) {
            *value = *kind;
        }
    }

    /// The kind of every value of the array literal at `site`: those a push grows it by, or its elements joined.
    pub(in crate::aot::residual) fn values(&self, site: (u32, u32)) -> Val {
        super::super::reuse::note(|reads| reads.array(site));
        match self.grown(site) {
            Some(kind) => *kind,
            None => self.arrays.iter().find(|(at, _)| *at == site).map_or(
                Val::Unset,
                |(_, elements)| {
                    elements
                        .iter()
                        // The elements side by side, not a chain of joins: their hull, no bound widened.
                        .fold(Val::Unset, |kind, element| {
                            kind.hull(element, &self.run.lattice)
                        })
                },
            ),
        }
    }

    /// The kind of element `index` of the array literal built at `site`.
    pub(in crate::aot::residual) fn element(&self, site: (u32, u32), index: usize) -> Option<&Val> {
        super::super::reuse::note(|reads| reads.array(site));
        self.arrays.iter().find(|(at, _)| *at == site)?.1.get(index)
    }

    /// Whether an indexed store writes the array literal at `site` after its definitions (`Facts::stored`).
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

/// The elements of the array literal at `site`, which gains an empty entry where it has none yet (`Facts::arrays`).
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
pub(in crate::aot::residual) fn sized_holes(facts: &mut Facts, site: (u32, u32), length: usize) {
    if !facts.sized.contains(&(site, length)) {
        facts.sized.push((site, length));
    }
    let run = facts.run.clone();
    let elements = elements_at(facts, site);
    elements.resize(length.max(elements.len()), Val::Unset);
    for element in elements.iter_mut() {
        *element = element.join(&Val::Undefined, &run.lattice);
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
    // A literal that grows is built empty and its elements pushed in order (`grow_literal` keeps one of no holes).
    if facts.grown((function, pc)).is_some() {
        facts.push((function, pc), &pushed_kind(&value)?);
        return Ok(());
    }
    let index = instruction.imm() as usize;
    let run = facts.run.clone();
    let elements = elements_at(facts, (function, pc));
    if elements.len() <= index {
        elements.resize(index + 1, Val::Unset);
    }
    elements[index] = elements[index].join(&value, &run.lattice);
    Ok(())
}

/// The kind a growing array holds a value of kind `value` as: a string as its string value's word (`Val::Str`); a
/// number, `undefined` or a pointer as itself.
pub(in crate::aot::residual) fn pushed_kind(value: &Val) -> Result<Val, String> {
    match value {
        value if value.string() || value.held_bytes() => Ok(Val::Str),
        value if value.numeric_or_undefined() || value.is_pointer() || *value == Val::Unset => {
            Ok(*value)
        }
        value => Err(format!("a growing array of {value:?}")),
    }
}

/// Makes the array literal at `site`, of `length` elements, a growing array: its elements, which leave no hole, become
/// the values it is built with by pushes (`define_element`).
fn grow_literal(facts: &mut Facts, site: (u32, u32), length: usize) -> Result<(), String> {
    let at = facts.arrays.iter().position(|(at, _)| *at == site);
    let elements = at.map(|at| facts.arrays.remove(at).1).unwrap_or_default();
    if elements.len() != length || elements.contains(&Val::Unset) {
        return Err(format!("a literal of holes at {site:?} past its end"));
    }
    facts.stored.retain(|at| *at != site);
    for element in &elements {
        facts.push(site, &pushed_kind(element)?);
    }
    Ok(())
}

/// Joins `value` into each element of its array literal the key may name: the key's fact bounds it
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
    let Some((array, shared)) = element_target(cx, (pc, state), instruction, facts)? else {
        return Ok(());
    };
    let (site, key) = (array.site, instruction.register_c());
    // A store into a growing array (or a literal of no elements, which a store grows as a push does) joins its value
    // into the array's values, whatever the key; a key past the literal's end is covered by `push_store`.
    if grows_at(facts, site) {
        return push_store(state, rels, (key, array, shared), (site, &value), facts);
    }
    // This round's facts: a `new Array(n)` the same round constructs is already sized there.
    let length =
        literal_length(cx.bodies, facts, site).ok_or("an element store into no literal")?;
    let kind = register(state, key)?;
    if matches!(kind, Val::Unset) {
        return Ok(());
    }
    let span = literal_span((state, rels, facts), (key, array, shared), &kind, length)?;
    let Some((low, high)) = span else {
        // A key past the literal, where the run has an exact fallback, makes it a growing array; the store then
        // joins its values (`grow_literal`).
        grow_literal(facts, site, length)?;
        return store_element(cx, (pc, state), rels, instruction, facts);
    };
    join_span(facts, site, length, (low, high), &value);
    Ok(())
}

/// The array an indexed store writes, as its `Bound` and whether it is a union's (`shared`): `None` where no round has
/// solved the base yet, which the store then leaves alone.
fn element_target(
    cx: &Context<'_>,
    (pc, state): (usize, &[Val]),
    instruction: WideInstruction,
    facts: &Facts,
) -> Result<Option<(Bound, bool)>, String> {
    let (site, shared) = match register(state, instruction.register_b())? {
        Val::Array(function, pc) => ((function, pc), false),
        Val::Arrays(sites) => (super::super::union::union_site(facts, &sites.get())?, true),
        Val::Unset => return Ok(None),
        other => return Err(format!("an element store into {other:?}")),
    };
    let holder = super::super::ops::holder(cx, pc, instruction.register_b());
    Ok(Some((Bound { site, holder }, shared)))
}

/// Whether an indexed store at the array literal `site` grows it: it is a growing array, or a literal of no elements
/// (which a store grows as a push does), which the store reads both facts of in this order.
fn grows_at(facts: &Facts, site: (u32, u32)) -> bool {
    let empty = facts.element(site, 0).is_none() && !facts.sized.iter().any(|(at, _)| *at == site);
    facts.grown(site).is_some() || empty
}

/// A store into a growing array (or a literal of no elements, which a store grows as a push does): joins its value
/// into the array's values. At a key no comparison bounded below its length, which may land past the end, its edge
/// grows the array with holes (`Edge::ArrayReserve`), each `undefined`.
fn push_store(
    state: &[Val],
    rels: &LeTable,
    (key, array, shared): (Register, Bound, bool),
    (site, value): ((u32, u32), &Val),
    facts: &mut Facts,
) -> Result<(), String> {
    let past = match register(state, key)? {
        Val::Unset => return Ok(()),
        _ if !shared && trails::in_bounds(state, rels, key, array) => false,
        Val::Int(range) | Val::Integer(range) if range.min >= 0 => true,
        // A key that may be negative or no int32, where the run has an exact fallback, is checked where it is
        // stored (`Emitter::element_grow`).
        kind if kind.rank().is_some() && facts.run.assume() => true,
        other => {
            return Err(format!(
                "an element store into a growing array at {other:?}"
            ));
        }
    };
    facts.push(site, &pushed_kind(value)?);
    if past {
        facts.push(site, &Val::Undefined);
    }
    Ok(())
}

/// The elements `low..=high` of a literal of `length` words that an indexed store at key `kind` may write: those an
/// in-bounds key or an int32 range below the length names. `None` where a key past the literal, which the run's exact
/// fallback makes a growing array (`grow_literal`), is still to be checked.
fn literal_span(
    (state, rels, facts): (&[Val], &LeTable, &Facts),
    (key, array, shared): (Register, Bound, bool),
    kind: &Val,
    length: usize,
) -> Result<Option<(usize, usize)>, String> {
    if trails::in_bounds(state, rels, key, array) {
        let range = kind.range().ok_or("a bounded index of no range")?;
        return Ok(Some((range.min.max(0) as usize, length.saturating_sub(1))));
    }
    match kind {
        Val::Int(range) if range.min >= 0 && range.max < length as i64 => {
            Ok(Some((range.min as usize, range.max as usize)))
        }
        _ if !shared && kind.rank().is_some() && facts.run.assume() => Ok(None),
        other => Err(format!(
            "an element store at {other:?}, not bounded into its literal"
        )),
    }
}

/// Joins `value` into the elements `low..=high` of the literal at `site`, of `length` words, which is marked stored
/// (`Facts::stored`): an indexed store writes it there.
fn join_span(
    facts: &mut Facts,
    site: (u32, u32),
    length: usize,
    (low, high): (usize, usize),
    value: &Val,
) {
    if !facts.stored.contains(&site) {
        facts.stored.push(site);
    }
    let run = facts.run.clone();
    let elements = elements_at(facts, site);
    if elements.len() < length {
        elements.resize(length, Val::Unset);
    }
    for element in &mut elements[low..=high] {
        *element = element.join(value, &run.lattice);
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
    let run = facts.run.clone();
    let elements = elements_at(facts, site);
    if elements.len() < count {
        elements.resize(count, Val::Unset);
    }
    for (index, element) in elements.iter_mut().take(count).enumerate() {
        let kind = match super::super::kinds::constant(cx.program, constant as usize + index) {
            Val::Bool(_) => Val::Boolean,
            kind => kind,
        };
        *element = element.join(&kind, &run.lattice);
    }
    Ok(())
}

/// The count of words of the array literal or construction at `site`: a literal's elements, `new Array()`'s none,
/// `new Array(n)`'s `n` holes (`Facts::sized`).
pub(in crate::aot::residual) fn literal_length(
    bodies: &super::super::bodies::Bodies,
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

/// Records each array literal whose identity the binary operator (or the branch on one, `compare_jump`) `instruction`
/// reads (`Facts::compared`).
pub(in crate::aot::residual) fn observe_identity(
    cx: &super::super::kinds::Context<'_>,
    state: &[Val],
    (instruction, compare_jump): (WideInstruction, bool),
    facts: &mut Facts,
) -> Result<(), String> {
    if !compare_jump && !quench_runtime::staged::meaning_facts::is_binary_instruction(instruction) {
        return Ok(());
    }
    for operand in [instruction.operand_b(), instruction.operand_c()] {
        if let Val::Array(function, pc) = super::super::kinds::operand(cx, state, operand)? {
            if !facts.compared.contains(&(function, pc)) {
                facts.compared.push((function, pc));
            }
        }
    }
    Ok(())
}
