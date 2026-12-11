//! Objects of a closed set of classes (`Val::Union`) and elements read at an index of a
//! bounded range (`Val::Int`) in a residual program. The set of classes a value may be of is a fact of the
//! closed program the analysis joins (Futamura: the polymorphic site specialized to the classes
//! that reach it), so a field the classes keep at one place reads with one load, and a method
//! call picks its callee by the object's class word among direct calls: no lookup, no cache, no
//! miss path. A class whose objects flow into a union carries its class in its first word
//! (`tagged`); the rest keep their layout.
use super::heap::{Facts, FIELD_BYTES};
use super::kinds::{register, Analysis, Context, FunctionKinds, Val};
use quench_runtime::bytecode::{FieldBase, FieldLookup, Register, WideInstruction};
use quench_runtime::staged::meaning_residual::is_get_field_opcode;
use quench_runtime::vm::native_rows::object_prototype_has;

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
            Some((_, field)) => kind.join(field),
            // A class lacking the field reads `undefined` where it has no field of it on its chain (`split_field`).
            None if held && !facts.inherits_field(*class, atom) => kind.join(&Val::Undefined),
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
        .filter_map(|class| facts.field(*class, atom).map(|(_, kind)| kind.clone()))
        .fold(value.clone(), |joined, kind| joined.join(&kind));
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
        .map(|class| match (own_closure(cx.facts, *class, atom), cx.facts.method(*class, atom)) {
            (Some(function), _) | (None, Some(&Val::Closure(function))) => {
                Ok(Target::Call(*class, function))
            }
            (None, None) => Ok(Target::Throws(*class)),
            _ => Err("a union's method that is no one closure".into()),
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
            .map_or(Val::Unset, |kinds| kinds.throws.clone());
        thrown.join(&throws)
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
    while at > 0 && !entered[at] {
        at -= 1;
        let read = code[at];
        if read.written_registers().any(|written| written == callee) {
            return is_get_field_opcode(read)
                && matches!(read.field_lookup(), Some(FieldLookup::Atom { atom: read_atom, base, .. })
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
fn copies(code: &[WideInstruction], entered: &[bool], pc: usize, a: Register, b: Register) -> bool {
    let mut at = pc;
    while at > 0 && !entered[at] {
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
fn jump_targets(code: &[WideInstruction]) -> Vec<bool> {
    let mut entered = vec![false; code.len() + 1];
    for (at, instruction) in code.iter().enumerate() {
        quench_runtime::bytecode::for_each_instruction_successor(at, *instruction, |next| {
            if next != at + 1 && next < entered.len() {
                entered[next] = true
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
            .map_or(Val::Unset, |kinds| kinds.returns.clone());
        returns = returns.join(&known);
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
        .fold(Val::Unset, |kind, element| kind.hull(element));
    alike(&elements, &kind)
        .then_some(kind)
        .ok_or_else(|| "array elements held unlike".into())
}

/// Whether each of `parts` is held as `whole` is: its numeric rank, or a pointer (`undefined` among maybe-`undefined`
/// objects their 0).
pub(super) fn alike(parts: &[Val], whole: &Val) -> bool {
    parts.iter().all(|part| {
        *part == Val::Unset
            || (part.rank().is_some() && part.rank() == whole.rank())
            || (part.is_pointer() && whole.is_pointer())
            || (*part == Val::Boolean && *whole == Val::Boolean)
            || (part.whole() && part == whole)
            // A hole of `new Array(n)` among objects is their word 0 (`Emitter::holes`).
            || (*part == Val::Undefined && whole.holds_undefined())
            || holed(part, whole)
    })
}

/// Whether `part` is held as the hole-carrying `whole` is: an int32 or `undefined` of an `Optional`, a binary64 or
/// `undefined` of a `NumberOptional`, each a binary64 with its hole NaN.
fn holed(part: &Val, whole: &Val) -> bool {
    match whole {
        Val::Optional(..) => {
            part.rank() == Some(super::kinds::RANK_INT32)
                || matches!(part, Val::Undefined | Val::Optional(..))
        }
        Val::NumberOptional(_) => {
            part.rank().is_some()
                || matches!(
                    part,
                    Val::Undefined | Val::Optional(..) | Val::NumberOptional(_)
                )
        }
        _ => false,
    }
}

/// Every kind the solved functions and the facts hold, except the values the growing arrays hold (`Facts::grown`).
fn held_kinds<'a>(
    functions: &'a [Option<FunctionKinds>],
    facts: &'a Facts,
) -> impl Iterator<Item = &'a Val> + 'a {
    let kinds = functions.iter().flatten().flat_map(|kinds| {
        kinds
            .params
            .iter()
            .chain([&kinds.this, &kinds.returns])
            .chain(kinds.states.values())
    });
    let held = facts
        .classes
        .iter()
        .chain(&facts.methods)
        .flatten()
        .map(|(_, kind)| kind)
        .chain(facts.arrays.iter().flat_map(|(_, elements)| elements))
        .chain(facts.env.iter().flatten());
    kinds.chain(held)
}

/// Each distinct one of `unions` once, at its last place. Linking a union moves its group to the end of the groups,
/// so a group's place is that of its last union, and a union met again changes no group: the links and their order
/// are those of `unions` whole.
pub(super) fn last_distinct<T: PartialEq>(unions: Vec<T>) -> Vec<T> {
    let mut kept: Vec<T> = Vec::new();
    for union in unions.into_iter().rev() {
        if !kept.contains(&union) {
            kept.push(union);
        }
    }
    kept.reverse();
    kept
}

/// Links the growing arrays a union holds: the sites of every union of arrays the kinds hold (`array_union`) form one
/// group, whose members' values are their join, so each member's record holds the one representation a read through
/// the union takes. A member no `push` or `new Array(n)` grows takes the growing layout, holding its elements.
pub(super) fn link_arrays(functions: &[Option<FunctionKinds>], facts: &mut Facts) {
    let union_of = |kind: &Val| array_union(kind).map(|sites| sites.to_vec());
    // `held_kinds`' order, with each function's states read from the unions its solve took of them.
    let mut unions: Vec<Vec<(u32, u32)>> = Vec::new();
    for kinds in functions.iter().flatten() {
        let signature = kinds.params.iter().chain([&kinds.this, &kinds.returns]);
        unions.extend(signature.filter_map(union_of));
        unions.extend(kinds.state_unions.iter().map(|sites| sites.to_vec()));
    }
    let held = held_kinds(&[], facts).chain(facts.grown.iter().map(|(_, kind)| kind));
    unions.extend(held.filter_map(union_of));
    let mut groups: Vec<Vec<(u32, u32)>> = Vec::new();
    for sites in last_distinct(unions) {
        let mut group = sites;
        groups.retain(|other| {
            let linked = other.iter().any(|site| group.contains(site));
            if linked {
                group.extend(other.iter().copied());
            }
            !linked
        });
        group.sort_unstable();
        group.dedup();
        groups.push(group);
    }
    for group in groups.into_iter().filter(|group| group.len() > 1) {
        // A literal no push grows grows as a union member: its record is the growing layout, holding its elements.
        for site in &group {
            if facts.grown(*site).is_none() {
                let values = facts.values(*site);
                facts.push(*site, &values);
            }
        }
        let joined = group
            .iter()
            .filter_map(|site| facts.grown(*site).cloned())
            .fold(Val::Unset, |joined, kind| joined.join(&kind));
        for site in &group {
            facts.set_grown(*site, &joined);
        }
    }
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
        .fold(Val::Unset, |joined, kind| joined.join(kind)))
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

/// The decline of a union whose classes keep a field at different places (`Analysis::field_place`), which notes the
/// fact (`Analysis::split_fields`): the text is for the report alone.
const SPLIT_FIELDS: &str = "a union's field at different places";

/// Reorders the fields of the classes of each union the solved kinds hold, so a field all of a union's classes hold sits
/// at one index in each (`field_place`): the shared fields, by atom, lead every class's list and the rest keep their
/// order. A class keeps its size. Where the reorders leave a union misaligned (a class of two unions), the layout is kept.
pub(super) fn align_fields(facts: &mut Facts, functions: &[Option<FunctionKinds>]) {
    let mut unions: Vec<Vec<u32>> = held_kinds(functions, facts)
        .filter_map(|kind| match kind {
            Val::Union(classes, _) | Val::Dynamic(classes, _) => Some(classes.get().to_vec()),
            _ => None,
        })
        .collect();
    unions.sort_unstable();
    unions.dedup();
    let units = align_units(facts, &unions);
    for classes in &unions {
        widen_shared(facts, classes);
    }
    let misaligned: Vec<Vec<u32>> = units
        .iter()
        .filter(|classes| !aligned(facts, classes))
        .cloned()
        .collect();
    if misaligned.is_empty() {
        return;
    }
    let before = facts.clone();
    for classes in &misaligned {
        let shared = shared_atoms(facts, classes);
        for class in classes {
            lead(facts, *class, &shared);
        }
    }
    if units.iter().any(|classes| !aligned(facts, classes)) {
        *facts = before;
    }
}

/// The groups of classes a field must sit at one index in: each union, and each set of two or more of a union's classes
/// that hold a field only some of the union's classes hold (`split_field`), sorted and deduplicated.
fn align_units(facts: &Facts, unions: &[Vec<u32>]) -> Vec<Vec<u32>> {
    let mut units = unions.to_vec();
    for classes in unions {
        for atom in held_atoms(facts, classes) {
            let holders: Vec<u32> = classes
                .iter()
                .copied()
                .filter(|class| facts.field(*class, atom).is_some())
                .collect();
            if holders.len() >= 2 && holders.len() < classes.len() {
                units.push(holders);
            }
        }
    }
    units.sort_unstable();
    units.dedup();
    units
}

/// The atoms any of the `classes` holds a field of, sorted.
fn held_atoms(facts: &Facts, classes: &[u32]) -> Vec<u32> {
    let mut atoms: Vec<u32> = classes
        .iter()
        .filter_map(|class| facts.classes.get(*class as usize))
        .flatten()
        .map(|(atom, _)| *atom)
        .collect();
    atoms.sort_unstable();
    atoms.dedup();
    atoms
}

/// Whether every field the `classes` share sits at one index in each of them.
fn aligned(facts: &Facts, classes: &[u32]) -> bool {
    shared_atoms(facts, classes).iter().all(|atom| {
        let indices: Vec<usize> = classes
            .iter()
            .filter_map(|class| facts.field(*class, *atom).map(|(at, _)| at))
            .collect();
        indices.windows(2).all(|pair| pair[0] == pair[1])
    })
}

/// The atoms every one of the `classes` holds a field of, sorted.
fn shared_atoms(facts: &Facts, classes: &[u32]) -> Vec<u32> {
    let Some((first, rest)) = classes.split_first() else {
        return Vec::new();
    };
    let mut atoms: Vec<u32> = facts
        .classes
        .get(*first as usize)
        .into_iter()
        .flatten()
        .map(|(atom, _)| *atom)
        .filter(|atom| {
            rest.iter()
                .all(|class| facts.field(*class, *atom).is_some())
        })
        .collect();
    atoms.sort_unstable();
    atoms
}

/// Whether a field each class of a union holds as one of `kinds` can hold their join `joined` in every class: numbers
/// as the wider word, closures as the set's word, strings as the string value's word.
fn widens(kinds: &[Val], joined: &Val) -> bool {
    let all = |test: fn(&Val) -> bool| kinds.iter().all(test) && test(joined);
    all(|kind| kind.rank().is_some())
        || all(|kind| kind.closures().is_some())
        || (kinds.iter().all(Val::string) && *joined == Val::Str)
}

/// Gives a field all of a union's `classes` hold the join of its kinds in each, so one read of the union finds one
/// representation (`alike`): an int32 in one class and a binary64 in another are both binary64; a closure in each, the
/// set of them (`widens`).
fn widen_shared(facts: &mut Facts, classes: &[u32]) {
    for atom in shared_atoms(facts, classes) {
        let kinds: Vec<Val> = classes
            .iter()
            .filter_map(|class| facts.field(*class, atom))
            .map(|(_, kind)| kind.clone())
            .collect();
        let joined = kinds
            .iter()
            .fold(Val::Unset, |joined, kind| joined.join(kind));
        if alike(&kinds, &joined) || !widens(&kinds, &joined) {
            continue;
        }
        for class in classes {
            let fields = facts.classes.get_mut(*class as usize).into_iter().flatten();
            for (_, kind) in fields.filter(|(held, _)| *held == atom) {
                *kind = joined.clone();
            }
        }
    }
}

/// Moves the fields of `class` whose atoms are `shared` (sorted) to the front of its list, in atom order.
fn lead(facts: &mut Facts, class: u32, shared: &[u32]) {
    let Some(fields) = facts.classes.get_mut(class as usize) else {
        return;
    };
    let (mut lead, rest): (Vec<(u32, Val)>, Vec<(u32, Val)>) = fields
        .drain(..)
        .partition(|(atom, _)| shared.binary_search(atom).is_ok());
    lead.sort_unstable_by_key(|(atom, _)| *atom);
    fields.extend(lead.into_iter().chain(rest));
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
                    .map(|(index, kind)| (self.field_offset(*class, index), kind.clone()))
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| format!("field {atom} of {classes:?} no store wrote"))?;
        let offset = places
            .first()
            .map(|(offset, _)| *offset)
            .ok_or("a field of no class")?;
        let kinds: Vec<Val> = places.iter().map(|(_, kind)| kind.clone()).collect();
        let kind = kinds.iter().fold(Val::Unset, |kind, part| kind.join(part));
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
