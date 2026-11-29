//! The whole-program solve of one closed world: the flows, the call targets, and the least-solution
//! types, refined by the closed-set dispatch the types then prove.
//!
//! The solve is one pass for the bindings, one flow per type pass, and one refinement of the call
//! candidates. A refinement can narrow a method read's closed set (a `run` over `TaskControlBlock.task`
//! excludes `TaskControlBlock.run` itself), which changes the receivers the next solve sees; the solve
//! restarts from the bottom with the narrowed sets and settles again, a bounded number of times.

use std::collections::BTreeMap;

use super::census::Census;
use super::flow::{self, FunctionFlow, Shared};
use super::host::Hosts;
use super::scope::Scope;
use super::types::{self, Types};
use super::value::{Class, Key};
use super::{method_site, AotFacts};
use crate::bytecode::ResidualProgram;
use crate::staged::DecodeContext;
use crate::typed_ir::Type;
use super::gate::World;

/// The most refinements of the closed sets the solve makes before it accepts the types.
const REFINEMENTS: usize = 3;

/// The facts of `program` in `world`: none where it is open.
pub(super) fn analyze(program: &ResidualProgram, world: World) -> AotFacts {
    if world == World::Open { return AotFacts::default(); }
    let scope = Scope::of(program);
    let decode = DecodeContext::of(program);
    let records: &[crate::bytecode::Register] = &program.method_arguments;
    let no_resolved: BTreeMap<Key, u32> = BTreeMap::new();
    let no_constants: BTreeMap<Key, f64> = BTreeMap::new();
    let no_hosts = Hosts::empty();
    let untyped = |resolved: &BTreeMap<Key, u32>| typed_flows(program, &Shared {
        scope: &scope, decode, records, hosts: &no_hosts, constants: &no_constants, resolved }, None);
    let first = untyped(&no_resolved);
    let first_census = census_of(&first, world);
    let hosts = Hosts::of(program, &first_census);
    let constants = flow::constant_bindings(&first);
    let resolved = first_census.singles();
    let shared = Shared { scope: &scope, decode, records, hosts: &hosts, constants: &constants, resolved: &resolved };
    let typed = |types: Option<&Types>| typed_flows(program, &shared, types);
    let flows = typed(None);
    let census = census_of(&flows, world);
    let mut facts = AotFacts {
        field_sites: flows.iter().map(|flow| flow.field_owners.len()).sum(),
        call_sites: flows.iter().map(|flow| flow.calls.iter().filter(|call| call.target == flow::Target::Register).count()).sum(),
        ..AotFacts::default()
    };
    collect(&mut facts, &flows, &census);
    let (settled, found, pairs) = solve_and_refine(&mut facts, &flows, &census, &typed);
    if settled { derive(&mut facts, &found, &pairs); }
    if crate::trace::Channel::AotLanes.on() { trace(&facts, world, program, &found); }
    facts
}

/// The flows of every function, with or without the types a pass found.
fn typed_flows(program: &ResidualProgram, shared: &Shared<'_>, types: Option<&Types>) -> Vec<FunctionFlow> {
    (0..program.function_count())
        .map(|id| program.with_record(id, |function| flow::analyze_function(id as u32, function, shared, types)))
        .collect()
}

/// The census of `flows`, opened where the world lets run-time code write globals or members.
fn census_of(flows: &[FunctionFlow], world: World) -> Census {
    let mut census = Census::of(flows);
    if world == World::Locals { census.open_to_global_code(); }
    census
}

/// The call targets, closed sets, constructions, prototype fields and numbers of `flows`.
fn collect(facts: &mut AotFacts, flows: &[FunctionFlow], census: &Census) {
    for (id, flow) in flows.iter().enumerate() {
        let id = id as u32;
        for call in flow.calls.iter().filter(|call| call.target == flow::Target::Register) {
            collect_call(facts, id, call, census);
        }
        for &(base, atom) in &flow.prototype_writes {
            let Some(owner) = census.prototype_owner(base) else { continue };
            let fields = facts.prototype_fields.entry(owner).or_default();
            if !fields.contains(&atom) { fields.push(atom); }
        }
        if flow.numbers.iter().any(Option::is_some) { facts.numbers.insert(id, flow.numbers.clone()); }
    }
}

/// One register call's target, closed set or construction, or its known host operation.
fn collect_call(facts: &mut AotFacts, id: u32, call: &flow::Call, census: &Census) {
    if let Some(host) = call.host { facts.host_calls.insert((id, call.pc), host); return; }
    if !call.construct && let Some(set) = census.candidates(call.callee) {
        facts.call_candidates.insert((id, call.pc), set.iter().copied().collect());
    }
    let Some(target) = census.target(call.callee) else { return };
    let guessed = census.guessed(call.callee);
    if call.construct {
        if !guessed { facts.construct_targets.insert((id, call.pc), target); }
    } else {
        facts.call_targets.insert((id, call.pc), target);
        if guessed { facts.guessed_calls.insert((id, call.pc)); }
    }
}

/// The least-solution types, refined by the closed sets they prove: the settled types and the
/// `(class, field atom)` pairs the layouts are built from.
fn solve_and_refine(facts: &mut AotFacts, flows: &[FunctionFlow], census: &Census,
    typed: &impl Fn(Option<&Types>) -> Vec<FunctionFlow>) -> (bool, Types, Vec<(u32, u32)>) {
    let (mut settled, mut found) = solve(facts, flows, census, typed);
    let mut pairs = Vec::new();
    let mut rounds = 0;
    while settled {
        let before = facts.call_candidates.clone();
        pairs = refine(facts, &found, census, typed);
        if facts.call_candidates == before || rounds >= REFINEMENTS { break; }
        rounds += 1;
        (settled, found) = solve(facts, flows, census, typed);
    }
    (settled, found, pairs)
}

/// The least solution of the type system: each pass reads the types the one before found, and the
/// first pass that changes nothing is the solution. The solve restarts from the bottom on a narrowed
/// world, so a closed set the earlier passes widened is not carried into the next one.
fn solve(facts: &AotFacts, flows: &[FunctionFlow], census: &Census,
    typed: &impl Fn(Option<&Types>) -> Vec<FunctionFlow>) -> (bool, Types) {
    let mut found = Types::of(flows, facts, census).bottom();
    let mut settled = false;
    for _ in 0..types::TYPE_PASSES {
        let next = Types::of(&typed(Some(&found)), facts, census);
        settled = next == found;
        found = next;
        if settled { break; }
    }
    (settled, found)
}

/// The field owners, `this` classes and closed-set dispatches of a flow over `found`, and the
/// `(class, atom)` pairs its proven field owners give the layouts.
fn refine(facts: &mut AotFacts, found: &Types, census: &Census,
    typed: &impl Fn(Option<&Types>) -> Vec<FunctionFlow>) -> Vec<(u32, u32)> {
    let flows = typed(Some(found));
    let mut pairs = Vec::new();
    let mut owners = BTreeMap::new();
    let mut classes = BTreeMap::new();
    let mut this = BTreeMap::new();
    for (id, flow) in flows.iter().enumerate() {
        let id = id as u32;
        for (&pc, &class) in &flow.field_owners {
            if matches!(class, Class::Never | Class::Many) { continue; }
            classes.insert((id, pc), class);
            if let Class::One { class, .. } = class {
                owners.insert((id, pc), class);
                if let Some(&atom) = flow.field_atoms.get(&pc) { pairs.push((class, atom)); }
            }
        }
        if let Class::One { class, .. } = found.this_class(id) { this.insert(id, class); }
        refine_calls(facts, id, flow, census);
    }
    facts.field_owners = owners;
    facts.field_classes = classes;
    facts.this_classes = this;
    pairs
}

/// The calls of `flow` a closed-set dispatch proves, or a method read's one guess names.
fn refine_calls(facts: &mut AotFacts, id: u32, flow: &FunctionFlow, census: &Census) {
    for call in flow.calls.iter().filter(|call| call.target == flow::Target::Register && !call.construct) {
        if call.host.is_some() || facts.call_targets.contains_key(&(id, call.pc)) { continue; }
        if let Some(classes) = call.receiver.class.set()
            && let Some((atom, instance)) = method_site(call.callee.origin)
        {
            let bodies: Vec<u32> = (0..u64::BITS).filter(|bit| classes & (1 << bit) != 0)
                .filter_map(|bit| census.member_on(bit, instance, atom)).collect();
            if bodies.len() == classes.count_ones() as usize && (super::census::MIN_CANDIDATES..=super::census::MAX_CANDIDATES).contains(&bodies.len()) {
                facts.call_candidates.insert((id, call.pc), bodies.into_boxed_slice());
                facts.guessed_calls.remove(&(id, call.pc));
                continue;
            }
        }
        let Some(target) = census.target(call.callee) else { continue };
        facts.call_targets.insert((id, call.pc), target);
        if census.guessed(call.callee) { facts.guessed_calls.insert((id, call.pc)); }
        facts.call_candidates.remove(&(id, call.pc));
    }
}

/// The field types, layouts and fixed arrays the settled types and owner pairs describe.
fn derive(facts: &mut AotFacts, found: &Types, pairs: &[(u32, u32)]) {
    facts.field_types = found.fields.iter().map(|(atom, ty)| (*atom, known(*ty))).collect();
    facts.field_types_on = found.member_on_types().iter().filter(|((_, instance, _), _)| *instance)
        .map(|((class, _, atom), ty)| ((*class, *atom), known(*ty))).collect();
    facts.field_classes_on = facts.field_types_on.keys()
        .filter_map(|&(class, atom)| found.class_on(class, true, atom).map(|owner| ((class, atom), owner))).collect();
    facts.layouts = layouts(facts, pairs);
    facts.element_types = found.bindings.iter().filter_map(|(key, ty)| match key {
        Key::Element(atom) => Some((*atom, known(*ty))), _ => None }).collect();
    facts.arrays = fields_arrays(found);
    facts.arrays_on = field_arrays_on(found);
}

/// The layout of each constructed class: its own field types where it stores them, the name's otherwise.
fn layouts(facts: &AotFacts, pairs: &[(u32, u32)]) -> BTreeMap<u32, Vec<(u32, Type)>> {
    let mut layouts = BTreeMap::new();
    for &class in &facts.constructed_functions() {
        let own = |atom: u32| facts.field_type_on(class, atom).unwrap_or_else(|| facts.field_type(atom));
        let mut fields: Vec<(u32, Type)> = pairs.iter().filter(|(owner, _)| *owner == class)
            .map(|(_, atom)| (*atom, own(*atom))).collect();
        for &atom in facts.prototype_fields.get(&class).map_or(&[][..], |fields| fields) {
            if !fields.iter().any(|(name, _)| *name == atom) { fields.push((atom, own(atom))); }
        }
        fields.sort_by_key(|(atom, _)| *atom);
        fields.dedup_by_key(|(atom, _)| *atom);
        layouts.insert(class, fields);
    }
    layouts
}

/// The fixed arrays the fields hold, by field name, joined across the classes that store them.
fn fields_arrays(found: &Types) -> BTreeMap<u32, super::value::FixedArray> {
    let mut arrays = BTreeMap::new();
    for (key, array) in found.arrays() {
        let atom = match key {
            Key::Member(atom) | Key::MemberOn { atom, .. } => *atom,
            _ => continue,
        };
        let array = found.array(*key).unwrap_or(*array);
        arrays.entry(atom).and_modify(|current: &mut super::value::FixedArray| *current = current.join(array)).or_insert(array);
    }
    arrays
}

/// The fixed arrays each class's own field stores, by `(class, atom)`.
fn field_arrays_on(found: &Types) -> BTreeMap<(u32, u32), super::value::FixedArray> {
    found.arrays().iter().filter_map(|(key, array)| match key {
        Key::MemberOn { class, instance: true, atom } => Some(((*class, *atom), found.array(*key).unwrap_or(*array))),
        _ => None,
    }).collect()
}

/// A type as the facts keep it: none the solve saw no value of is any value.
fn known(ty: Type) -> Type {
    if ty == Type::NEVER { Type::ANY } else { ty }
}

/// The closed-world trace of `facts`, for a measurement or a failing closed-world check.
fn trace(facts: &AotFacts, world: World, program: &ResidualProgram, found: &Types) {
    let named = |atom: &u32| program.atoms.get(*atom as usize).map_or("?", |name| name.as_ref());
    eprintln!("aot-lanes: field types {:?}", facts.field_types.iter().map(|(atom, ty)| (named(atom), *ty)).collect::<Vec<_>>());
    let audit = facts.audit();
    eprintln!("aot-lanes: any fields {} of {}", audit.any_fields, audit.field_names);
    eprintln!("aot-lanes: closed world {world:?}: {} call targets ({} guessed), {} closed sets, {} constructions, {} field owners, {} this classes",
        facts.call_targets.len(), facts.guessed_calls.len(), facts.call_candidates.len(), facts.construct_targets.len(), facts.field_owners.len(), facts.this_classes.len());
    eprintln!("aot-lanes: numbers {} functions, prototype fields {} functions, field types {}", facts.numbers.len(), facts.prototype_fields.len(), facts.field_types.len());
    eprintln!("aot-lanes: S2 fields {}/{} proven, {} unproven; calls/constructions {}/{} proven, {} unproven",
        audit.proven_fields, audit.field_sites, audit.unproven_fields(), audit.proven_calls, audit.call_sites, audit.unproven_calls());
    eprintln!("aot-lanes: host calls {}", facts.host_calls.len());
    let text = |atom: u32| program.atoms.get(atom as usize).map_or("?", |name| name.as_ref()).to_string();
    eprintln!("aot-lanes: classes {:?}", found.class_trace().into_iter().map(|(key, class)| (match key {
        Key::Member(atom) | Key::Element(atom) => text(atom), Key::MemberOn { class, atom, .. } => format!("{class}.{}", text(atom)),
        other => format!("{other:?}") }, class)).collect::<Vec<_>>());
    for (&class, fields) in &facts.layouts {
        eprintln!("aot-lanes: layout class {class}: {:?}", fields.iter().map(|(atom, ty)| (named(atom), *ty)).collect::<Vec<_>>());
    }
    eprintln!("aot-lanes: element types {:?}", facts.element_types.iter().map(|(class, ty)| (*class, *ty)).collect::<Vec<_>>());
    eprintln!("aot-lanes: fixed arrays {:?}", facts.arrays.iter().map(|(atom, array)| (named(atom), *array)).collect::<Vec<_>>());
}
