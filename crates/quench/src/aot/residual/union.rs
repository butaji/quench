//! Objects of a closed set of classes (`Val::Union`) and elements read at an index of a
//! bounded range (`Val::Int`) in a residual program. The set of classes a value may be of is a fact of the
//! closed program the analysis joins (Futamura: the polymorphic site specialized to the classes
//! that reach it), so a field the classes keep at one place reads with one load, and a method
//! call picks its callee by the object's class word among direct calls: no lookup, no cache, no
//! miss path. A class whose objects flow into a union carries its class in its first word
//! (`tagged`); the rest keep their layout.
use super::heap::{FIELD_BYTES, Facts};
use super::kinds::{Analysis, Context, FunctionKinds, Val, register};
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{FieldBase, FieldLookup, Register, WideInstruction};
use quench_runtime::vm::native_rows::object_prototype_has;
use quench_runtime::staged::meaning::performed;
use quench_runtime::staged::meaning_facts::read_field_lookup;
#[path = "union/align.rs"]
mod align;
pub(super) use align::*;
#[path = "union/arrays.rs"]
mod arrays;
pub(super) use arrays::*;

/// What a method call on a union does for one receiver class: calls the class's closure (`Call`), or throws the
/// TypeError of calling the `undefined` its read gives a class with no method (`Throws`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Target {
    Call(u32, u32),
    Throws(u32),
}

impl Target {
    /// The class the target is for.
    pub(super) fn class(&self) -> u32 {
        match self {
            Self::Call(class, _) | Self::Throws(class) => *class,
        }
    }
}

/// The join of objects of classes `a` and `b`: one class's object, or their union.
pub(super) fn union(a: &[u32], b: &[u32]) -> Val {
    let mut classes: Vec<u32> = a.iter().chain(b).copied().collect();
    classes.sort_unstable();
    classes.dedup();
    match classes.as_slice() {
        [class] => Val::Object(*class),
        _ => Val::Union(classes.into(), false),
    }
}

/// The join of objects of classes `a` and `b`, either of which may be `null` or `undefined` where `absent` says so:
/// one class's maybe-absent object (`Val::Nullish`), or a maybe-absent union.
pub(super) fn nullable(a: &[u32], b: &[u32], absent: bool) -> Val {
    match (union(a, b), absent) {
        (joined, false) => joined,
        (Val::Object(class), true) => Val::Nullish(Some(class)),
        (Val::Union(classes, _), true) => Val::Union(classes, true),
        (other, true) => other,
    }
}

/// The kind of field `atom` of an object of one of `classes`: their method's closure, picked at
/// the call (`Val::Method`), where a class holds it on its prototype chain and no field shadows it;
/// a class with neither method nor field reads `undefined`, and its call throws (`targets`), unless
/// `Object.prototype` holds the name `name`. Else the join of the field's kinds (`field_place`
/// fixes it at one place at the emit).
pub(super) fn load_field(
    facts: &Facts,
    classes: &[u32],
    atom: u32,
    name: Option<&str>,
) -> Result<Val, String> {
    let methods = classes
        .iter()
        .filter(|class| facts.method(**class, atom).is_some())
        .count();
    let fields = classes
        .iter()
        .filter(|class| facts.field(**class, atom).is_some())
        .count();
    match (methods, fields) {
        (0, _) => Ok(own_fields(facts, classes, atom)),
        (all, 0) if all == classes.len() => Ok(Val::Method(atom)),
        // A chain a later store links (`Facts::protos`) may give the rest the method: nothing until the stores settle.
        (_, 0) if !facts.settled() => Ok(Val::Unset),
        // Each class either lacks the field on its own chain, which then holds the method, or holds an own field of one
        // closure that shadows it: the call runs that closure (`member`), as it runs another class's method.
        _ if facts.settled()
            && !name.is_some_and(object_prototype_has)
            && classes.iter().all(|class| dispatches(facts, *class, atom)) =>
        {
            Ok(Val::Method(atom))
        }
        _ => Err(format!(
            "a field of a union that {methods} of its {} classes hold as a method and {fields} as a field (atom {atom})",
            classes.len()
        )),
    }
}

/// Whether a call of method `atom` on an object of `class` runs one closure: its own field's, or its chain's method
/// where no link holds the field.
fn dispatches(facts: &Facts, class: u32, atom: u32) -> bool {
    match facts.field(class, atom) {
        Some(_) => own_closure(facts, class, atom).is_some(),
        None => no_field_on_chain(facts, class, atom),
    }
}

/// The join of the kinds of the fields `atom` the classes hold, each class's own (`Facts::field`).
fn own_fields(facts: &Facts, classes: &[u32], atom: u32) -> Val {
    let held = classes
        .iter()
        .any(|class| facts.field(*class, atom).is_some());
    classes
        .iter()
        .fold(Val::Unset, |kind, class| match facts.field(*class, atom) {
            Some((_, field)) => kind.join(field, &facts.run.lattice),
            // A class lacking the field reads `undefined` where it has no field of it on its chain (`split_field`).
            None if held && !facts.inherits_field(*class, atom) => {
                kind.join(&Val::Undefined, &facts.run.lattice)
            }
            None => kind,
        })
}

/// The one closure (no record's) an own field `atom` of `class` holds.
fn own_closure(facts: &Facts, class: u32, atom: u32) -> Option<u32> {
    match facts.field(class, atom) {
        Some((_, Val::Closure(function))) => Some(*function),
        _ => None,
    }
}

/// Whether `class` reads `atom` as a method or as no field on its chain: a class with no method (`targets`' `Throws`)
/// must hold no field of it, which would shadow or be the read.
fn no_field_on_chain(facts: &Facts, class: u32, atom: u32) -> bool {
    facts.method(class, atom).is_some() || !facts.inherits_field(class, atom)
}

/// Joins a field store's `value` into field `atom` of each of `classes`, and each class's kind of the field into the
/// others': a field a union writes is one kind in every class, so the store and any read through the union is one
/// place of one representation (`Analysis::field_place`).
pub(super) fn store_field(facts: &mut Facts, classes: &[u32], atom: u32, value: &Val) {
    let joined = classes
        .iter()
        .filter_map(|class| facts.field(*class, atom).map(|(_, kind)| *kind))
        .fold(*value, |joined, kind| joined.join(&kind, &facts.run.lattice));
    for class in classes {
        facts.store_field(*class, atom, &joined);
    }
}

/// What a `Method(atom)` call at `pc` does per receiver class: calls the class's closure (its own field's, else its
/// method), or, for a class with no method, throws the TypeError of calling `undefined` (`Throws`). The receiver must be the object the method was read
/// from (a receiver of another class would call another closure), so the read and the call must share a straight run
/// (`read_by_call`).
pub(super) fn targets(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
    atom: u32,
) -> Result<Vec<Target>, String> {
    let receiver = instruction.register_c();
    if !read_by_call(cx.bodies.code(cx.function), pc, instruction, atom) {
        return Err("a method of a union called on another receiver".into());
    }
    let classes = match register(state, receiver)? {
        Val::Union(classes, _) => classes,
        Val::Unset => return Ok(Vec::new()),
        other => return Err(format!("a union's method called on {other:?}")),
    };
    classes
        .get()
        .iter()
        .map(|class| {
            match (
                own_closure(cx.facts, *class, atom),
                cx.facts.method(*class, atom),
            ) {
                (Some(function), _) | (None, Some(&Val::Closure(function))) => {
                    Ok(Target::Call(*class, function))
                }
                (None, None) => Ok(Target::Throws(*class)),
                _ => Err("a union's method that is no one closure".into()),
            }
        })
        .collect()
}

/// The closures the `Call` targets run.
pub(super) fn callees(targets: &[Target]) -> Vec<u32> {
    targets
        .iter()
        .filter_map(|target| match target {
            Target::Call(_, function) => Some(*function),
            Target::Throws(_) => None,
        })
        .collect()
}

/// What the throws of `functions` join: each function's `throws` (`FunctionKinds::throws`).
pub(super) fn thrown_by(cx: &Context<'_>, functions: &[u32]) -> Val {
    functions.iter().fold(Val::Unset, |thrown, function| {
        let throws = cx
            .functions
            .get(*function as usize)
            .and_then(Option::as_ref)
            .map_or(Val::Unset, |kinds| kinds.throws);
        thrown.join(&throws, &cx.facts.run.lattice)
    })
}

/// Whether the call at `pc` is a method call on a union with a class that has no method, which throws
/// (`union::Target::Throws`).
pub(super) fn not_callable(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
) -> bool {
    if instruction.op().control_flow_layout() != quench_runtime::bytecode::ControlFlowLayout::Call {
        return false;
    }
    let Some(Val::Method(atom)) = state.get(usize::from(instruction.register_b())) else {
        return false;
    };
    targets(cx, state, pc, instruction, *atom).is_ok_and(|targets| {
        targets
            .iter()
            .any(|target| matches!(target, Target::Throws(_)))
    })
}

/// Whether the straight run of instructions before the call at `pc` reads method `atom` of the
/// call's receiver into its callee and then writes neither, with no jump into the run.
// Why: matches the GetField opcode and its field lookup by hand to see whether a method read feeds the call.
// Delete by: a reads-by-call query on the staged row (staged/effects.rs) should answer this, replacing the opcode match.
fn read_by_call(code: &[WideInstruction], pc: usize, call: WideInstruction, atom: u32) -> bool {
    let entered = jump_targets(code);
    let (callee, receiver) = (call.register_b(), call.register_c());
    let mut at = pc;
    while at > 0 && !entered.contains(at) {
        at -= 1;
        let read = code[at];
        if read.written_registers().any(|written| written == callee) {
            return matches!(read_field_lookup(performed(read).as_ref()), Some(FieldLookup::Atom { atom: read_atom, base, .. })
                if read_atom == atom && base != FieldBase::THIS && base.register_index().is_some_and(|base| {
                    base == receiver || copies(code, &entered, at, base, receiver)
                }));
        }
        let mut only_on = true;
        quench_runtime::bytecode::for_each_instruction_successor(at, read, |next| {
            only_on &= next == at + 1
        });
        if !only_on || read.written_registers().any(|written| written == receiver) {
            return false;
        }
    }
    false
}

/// Whether registers `a` and `b` hold one value at `pc`: the straight run before it copies one into the other (a
/// register copy), and nothing in the run writes either after the copy.
fn copies(code: &[WideInstruction], entered: &BitSet, pc: usize, a: Register, b: Register) -> bool {
    let mut at = pc;
    while at > 0 && !entered.contains(at) {
        at -= 1;
        let step = code[at];
        // A register copy (the catalog's register-copy column) of one into the other.
        if step.op().copies_register() {
            let copy = (step.result_register(), step.register_b());
            if copy == (a, b) || copy == (b, a) {
                return true;
            }
        }
        if step
            .written_registers()
            .any(|written| written == a || written == b)
        {
            return false;
        }
    }
    false
}

/// Which instructions a jump reaches other than by falling through.
fn jump_targets(code: &[WideInstruction]) -> BitSet {
    let mut entered = BitSet::new(code.len() + 1);
    for (at, instruction) in code.iter().enumerate() {
        quench_runtime::bytecode::for_each_instruction_successor(at, *instruction, |next| {
            if next != at + 1 && next < entered.len() {
                entered.insert(next);
            }
        });
    }
    entered
}

/// The value a `Method(atom)` call defines: the join of what its closures return; each closure
/// is called with its class's object as `this`. A class with no method throws instead (`targets`).
pub(super) fn call(
    cx: &Context<'_>,
    state: &[Val],
    pc: usize,
    instruction: WideInstruction,
    atom: u32,
    arguments: Vec<Val>,
    calls: &mut Vec<super::kinds::Call>,
) -> Result<Val, String> {
    let mut returns = Val::Unset;
    for target in targets(cx, state, pc, instruction, atom)? {
        let Target::Call(class, function) = target else {
            continue;
        };
        let this = if super::ops::reads_this(cx, function) {
            Val::Object(class)
        } else {
            Val::Undefined
        };
        calls.push((function, arguments.clone(), this, None));
        let known = cx
            .functions
            .get(function as usize)
            .and_then(Option::as_ref)
            .map_or(Val::Unset, |kinds| kinds.returns);
        returns = returns.join(&known, &cx.facts.run.lattice);
    }
    Ok(returns)
}

/// The kind of an element of the array literal built at `site` read at an index in `0..=mask`:
/// the join of those elements, which must be held alike (one numeric rank, or pointers); the
/// literal must hold more than `mask` elements, so the read needs no bounds test.
pub(super) fn masked_element(cx: &Context<'_>, site: (u32, u32), mask: u32) -> Result<Val, String> {
    let length = super::heap::literal_length(cx.bodies, cx.facts, site).unwrap_or(0);
    if mask as usize >= length {
        return Err("an element at a masked index past its array literal".into());
    }
    let elements: Vec<Val> = (0..=mask as usize)
        .map(|index| cx.facts.element(site, index).cloned().unwrap_or(Val::Unset))
        .collect();
    let kind = elements
        .iter()
        .fold(Val::Unset, |kind, element| kind.hull(element, &cx.facts.run.lattice));
    alike(&elements, &kind)
        .then_some(kind)
        .ok_or_else(|| "array elements held unlike".into())
}

/// The sites of the arrays a kind may be one of, where it may be more than one: a union of arrays, or a dynamic word's.
pub(super) fn array_union(kind: &Val) -> Option<std::rc::Rc<[(u32, u32)]>> {
    match kind {
        Val::Arrays(sites) => Some(sites.get()),
        Val::Dynamic(_, sites) if sites.get().len() > 1 => Some(sites.get()),
        _ => None,
    }
}

/// The site a union of growing arrays reads and stores through: its first member, whose values the group shares. A
/// member that is no growing array declines (its records differ in layout).
pub(super) fn union_site(facts: &Facts, sites: &[(u32, u32)]) -> Result<(u32, u32), String> {
    match sites.first() {
        Some(first) if sites.iter().all(|site| facts.grown(*site).is_some()) => Ok(*first),
        _ => Err(format!("arrays of different layouts {sites:?}")),
    }
}

/// The join of the values of every member of a union of growing arrays.
pub(super) fn union_values(facts: &Facts, sites: &[(u32, u32)]) -> Result<Val, String> {
    union_site(facts, sites)?;
    Ok(sites
        .iter()
        .filter_map(|site| facts.grown(*site))
        .fold(Val::Unset, |joined, kind| joined.join(kind, &facts.run.lattice)))
}

/// The classes whose objects carry their class in their first word: those of every union the
/// solved kinds hold, so a method call on the union reads it (sorted).
pub(super) fn tagged(functions: &[Option<FunctionKinds>], facts: &Facts) -> Vec<u32> {
    let mut classes: Vec<u32> = held_kinds(functions, facts)
        .filter_map(|kind| match kind {
            Val::Union(classes, _) | Val::Dynamic(classes, _) => Some(classes.get().to_vec()),
            _ => None,
        })
        .flatten()
        .collect();
    classes.sort_unstable();
    classes.dedup();
    classes
}

impl Analysis {
    /// The words an object of `class` begins with before its fields: its class word, if tagged.
    fn header(&self, class: u32) -> usize {
        usize::from(self.tagged.binary_search(&class).is_ok())
    }

    /// Whether objects of `class` carry their class word.
    pub(super) fn is_tagged(&self, class: u32) -> bool {
        self.header(class) == 1
    }

    /// The byte offset of field `index` of an object of `class`.
    pub(super) fn field_offset(&self, class: u32, index: usize) -> usize {
        (self.header(class) + index) * FIELD_BYTES
    }

    /// The bytes of an object of `class`.
    pub(super) fn object_bytes(&self, class: u32) -> usize {
        self.facts.size(class) + self.header(class) * FIELD_BYTES
    }

    /// The byte offset and kind of field `atom` of an object of one of `classes`: one place in
    /// every class, its kinds held alike.
    pub(super) fn field_place(&self, classes: &[u32], atom: u32) -> Result<(usize, Val), String> {
        let places = classes
            .iter()
            .map(|class| {
                self.facts
                    .field(*class, atom)
                    .map(|(index, kind)| (self.field_offset(*class, index), *kind))
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| format!("field {atom} of {classes:?} no store wrote"))?;
        let offset = places
            .first()
            .map(|(offset, _)| *offset)
            .ok_or("a field of no class")?;
        let kinds: Vec<Val> = places.iter().map(|(_, kind)| *kind).collect();
        let kind = kinds.iter().fold(Val::Unset, |kind, part| {
            kind.join(part, &self.facts.run.lattice)
        });
        let one_place = places.iter().all(|(at, _)| *at == offset);
        if !(one_place && alike(&kinds, &kind)) {
            self.split_fields.set(true);
            return Err(SPLIT_FIELDS.to_string());
        }
        Ok((offset, kind))
    }

    /// The classes of a union that hold field `atom` and those that lack it and read `undefined` for it: no method, and
    /// no field of it on their prototype chain. `None` where every class holds it, or no class does.
    pub(super) fn split_field(&self, classes: &[u32], atom: u32) -> Option<(Vec<u32>, Vec<u32>)> {
        let (holders, absent): (Vec<u32>, Vec<u32>) = classes
            .iter()
            .partition(|class| self.facts.field(**class, atom).is_some());
        let undefined = absent.iter().all(|class| {
            self.facts.method(*class, atom).is_none() && !self.facts.inherits_field(*class, atom)
        });
        (!holders.is_empty() && !absent.is_empty() && undefined).then_some((holders, absent))
    }
}
