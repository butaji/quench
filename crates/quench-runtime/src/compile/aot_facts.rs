//! Closed-world facts for AOT: what holds of the program alone when no `eval`, `Function` or
//! dynamic import can add code (`SourceDemands`). Each fact is a dependency in the one
//! dependency system (`code_dependencies`), never a per-use check, and is read by every tier
//! that lowers the program (lane bodies, BaseJIT bodies), so no layer re-derives it.
//!
//! - Call targets: a call whose callee register holds a closure, or a binding written exactly
//!   once with one (`census`), names that function (direct call, inlinable).
//! - Number representations: registers that hold only Numbers at every read and write, as
//!   `Int32` or `Float64` (`flow`), so lane bodies keep them unboxed.
//!
//! The analyses run over the bytecode (`flow`, `effects`) and reuse its dataflow driver
//! (`dataflow.rs`), its successor table and its register uses. Owner: AOT facts.

mod blocks;
mod census;
mod effects;
mod flow;
mod gate;
mod scope;
#[cfg(test)]
mod tests;
mod truncation;
mod types;
mod value;

pub use truncation::truncated;

use std::collections::BTreeMap;

use crate::bytecode::ResidualProgram;
use crate::typed_ir::Representation;
use census::Census;
use flow::FunctionFlow;
pub use gate::World;
use scope::Scope;

/// The facts of one program.
#[derive(Default)]
pub struct AotFacts {
    /// `(function, pc)` of a plain call → the function it always calls, or, for a method read
    /// (`guessed_calls`), the one closure every store of its name writes.
    pub(crate) call_targets: BTreeMap<(u32, u32), u32>,
    /// The `call_targets` that are a method read's guess, not a proof: the receiver may hold another
    /// value of that name (a builtin's, a closure made again, a store through a computed key). Only a
    /// row that guards the callee it reaches takes one (`FunctionFacts::call_target`); one that drops
    /// the guard takes the proven ones only (`FunctionFacts::proven_call_target`).
    pub(crate) guessed_calls: std::collections::BTreeSet<(u32, u32)>,
    /// `(function, pc)` of a method call whose name the program stores two or more closures under → that closed set
    /// (`Census::candidates`), each a guess the call's records guard.
    pub(crate) call_candidates: BTreeMap<(u32, u32), Box<[u32]>>,
    /// `(function, pc)` of a construction (`new`) → the function it always constructs.
    pub(crate) construct_targets: BTreeMap<(u32, u32), u32>,
    /// Function id → register → the Number representation it always holds.
    pub(crate) numbers: BTreeMap<u32, Box<[Option<Representation>]>>,
    /// Per function, the names its `prototype` is given, in code order (`prototype_fields`).
    pub(crate) prototype_fields: BTreeMap<u32, Vec<u32>>,
    /// Per field name, the type of the values every store of it writes (`types`): what a slot of
    /// that name holds, which a tier keeps only under the slot's dependency.
    pub(crate) field_types: BTreeMap<u32, crate::typed_ir::Type>,
    /// `(function, pc)` of a named field read or store → the class (constructed function) of every object it
    /// reads or stores, from the settled types (`value::Class`): a guess, as the types are.
    pub(crate) field_owners: BTreeMap<(u32, u32), u32>,
    /// Per function, the class of every `this` its recorded calls pass, from the settled types: a guess.
    pub(crate) this_classes: BTreeMap<u32, u32>,
}

impl AotFacts {
    /// The names stored into `function`'s `prototype`, each once, in the order the program's code
    /// first stores them (`AotFacts::prototype_fields`): a guess of its prototype's layout after
    /// `constructor`, which a loader checks against the object it finds (`aot_image::symbols`).
    pub fn prototype_fields(&self, function: u32) -> &[u32] {
        self.prototype_fields
            .get(&function)
            .map_or(&[], |fields| fields.as_slice())
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.call_targets.is_empty()
            && self.call_candidates.is_empty()
            && self.construct_targets.is_empty()
            && self.numbers.is_empty()
    }

    /// The type of the values every store of field `atom` writes (`types`): a guess of what its
    /// slots hold, which a tier holds as the slot's type under the slot's dependency, so a store of
    /// anything else retires the code. Any value where a store may write the name unseen.
    pub fn field_type(&self, atom: u32) -> crate::typed_ir::Type {
        self.field_types
            .get(&atom)
            .copied()
            .unwrap_or(crate::typed_ir::Type::ANY)
    }

    /// The Any ratchet: how many field names the program stores whose type is `any`, and how many
    /// field names it stores at all (`field_types`). A proof that sharpens a field's type lowers the
    /// first count, so it can only fall as the solve and the lowerings sharpen the types.
    pub fn any_fields(&self) -> (usize, usize) {
        let any = self
            .field_types
            .values()
            .filter(|ty| **ty == crate::typed_ir::Type::ANY)
            .count();
        (any, self.field_types.len())
    }

    /// The functions some construction (`new`) always constructs.
    pub fn constructed_functions(&self) -> std::collections::BTreeSet<u32> {
        self.construct_targets.values().copied().collect()
    }

    /// The facts of function `function`, for its lowering.
    pub fn function_facts(&self, function: u32) -> FunctionFacts<'_> {
        FunctionFacts {
            facts: self,
            function,
        }
    }
}

/// The facts of one function.
pub struct FunctionFacts<'a> {
    facts: &'a AotFacts,
    function: u32,
}

impl<'a> FunctionFacts<'a> {
    /// The function the plain call at `pc` calls: proven, or a method read's guess (`AotFacts::guessed_calls`).
    /// A row taking it guards the callee it reaches.
    pub fn call_target(&self, pc: u32) -> Option<u32> {
        self.facts.call_targets.get(&(self.function, pc)).copied()
    }

    /// The functions the call at `pc` may call: its one target, or the closed set of a method read (`call_candidates`).
    pub fn call_targets(&self, pc: u32) -> Vec<u32> {
        match self.facts.call_candidates.get(&(self.function, pc)) {
            Some(set) => set.to_vec(),
            None => self.call_target(pc).into_iter().collect(),
        }
    }

    /// The function the plain call at `pc` always calls, proven: a row may drop its callee guard for it.
    pub fn proven_call_target(&self, pc: u32) -> Option<u32> {
        self.call_target(pc)
            .filter(|_| !self.facts.guessed_calls.contains(&(self.function, pc)))
    }

    /// The class (constructed function) of every object the named field read or store at `pc` reads or stores,
    /// where the settled types name one (`AotFacts::field_owners`): a guess, held under the layout's guard.
    pub fn field_owner(&self, pc: u32) -> Option<u32> {
        self.facts.field_owners.get(&(self.function, pc)).copied()
    }

    /// The class of every `this` the function's recorded calls pass (`AotFacts::this_classes`): a guess.
    pub fn this_class(&self) -> Option<u32> {
        self.facts.this_classes.get(&self.function).copied()
    }

    /// The function the construction (`new`) at `pc` always constructs.
    pub fn construct_target(&self, pc: u32) -> Option<u32> {
        self.facts
            .construct_targets
            .get(&(self.function, pc))
            .copied()
    }

    /// Per register, the Number representation it always holds.
    pub fn numbers(&self) -> Option<&'a [Option<Representation>]> {
        self.facts
            .numbers
            .get(&self.function)
            .map(|numbers| &**numbers)
    }
}

/// The facts of `program`, or none where the program can add code at run time.
pub fn analyze(program: &ResidualProgram) -> AotFacts {
    analyze_as(program, world(program))
}

/// How closed `program` is, as its source says (`gate`): an image keeps the answer its compile
/// found (`AotImage::world`), so a binary without the source frontend derives the same facts
/// again (`analyze_as`).
pub fn world(program: &ResidualProgram) -> World {
    gate::world(program)
}

/// The facts of `program` in `world`: none where it is open.
pub fn analyze_as(program: &ResidualProgram, world: World) -> AotFacts {
    if world == World::Open {
        return AotFacts::default();
    }
    let scope = Scope::of(program);
    // The first pass finds the bindings that hold one closure; the second reads their loads as
    // that closure, so a class object or prototype reached through a binding keeps its identity
    // and its methods prove per class, not per property name.
    let first = analyze_typed(program, &scope, &BTreeMap::new(), None);
    let resolved = census_of(&first, world).singles();
    let flows = analyze_typed(program, &scope, &resolved, None);
    let census = census_of(&flows, world);
    let mut facts = structural_facts(&flows, &census);
    let (found, settled) = solve_types(program, &scope, &resolved, &flows, &facts, &census);
    trace_solve(program, &found, settled);
    // A method read off a value whose class the solve found (`value::Class`, a field holding instances of one
    // class) resolves per class (`Origin::MemberOn`, a guess): the calls the passes above found no target for
    // take it from a flow over the settled types.
    if settled {
        let typed = analyze_typed(program, &scope, &resolved, Some(&found));
        resolve_class_reads(&mut facts, &typed, &found, &census);
        facts.field_types = found
            .fields
            .into_iter()
            .map(|(atom, ty)| (atom, settled_field_type(ty)))
            .collect();
    }
    trace_facts(program, world, &facts);
    facts
}

/// The field, return, parameter and binding types, solved from the bottom (`types`): each pass reads
/// the types the one before found, and the call targets the passes above proved; the least solution is
/// the first pass that changes nothing. A solve that does not settle in `TYPE_PASSES` keeps no type.
fn solve_types(
    program: &ResidualProgram,
    scope: &Scope,
    resolved: &BTreeMap<value::Key, u32>,
    flows: &[FunctionFlow],
    facts: &AotFacts,
    census: &Census,
) -> (types::Types, bool) {
    let mut found = types::Types::of(flows, facts, census).bottom();
    let mut settled = false;
    for _ in 0..types::TYPE_PASSES {
        let next = types::Types::of(
            &analyze_typed(program, scope, resolved, Some(&found)),
            facts,
            census,
        );
        settled = next == found;
        found = next;
        if settled {
            break;
        }
    }
    (found, settled)
}

/// The census of `flows`, opened to global code where the program is `World::Locals`: global code may
/// write any global or named member (`Census::open_to_global_code`).
fn census_of(flows: &[FunctionFlow], world: World) -> Census {
    let mut census = Census::of(flows);
    if world == World::Locals {
        census.open_to_global_code();
    }
    census
}

/// The flows of every function of `program`, with the bindings in `resolved` read as the closures they hold
/// and, once solved, the types in `types` applied.
fn analyze_typed(
    program: &ResidualProgram,
    scope: &Scope,
    resolved: &BTreeMap<value::Key, u32>,
    types: Option<&types::Types>,
) -> Vec<FunctionFlow> {
    (0..program.function_count())
        .map(|id| {
            program.with_record(id, |function| {
                flow::analyze_function(
                    id as u32,
                    function,
                    (
                        scope,
                        crate::staged::DecodeContext::of(program),
                        &program.method_arguments,
                    ),
                    resolved,
                    types,
                )
            })
        })
        .collect()
}

/// The facts the flows prove before any type is solved: the call and construction targets, the prototype
/// fields and the Number registers of each function.
fn structural_facts(flows: &[FunctionFlow], census: &Census) -> AotFacts {
    let mut facts = AotFacts::default();
    for (id, flow) in flows.iter().enumerate() {
        let id = id as u32;
        record_calls(&mut facts, id, flow, census);
        record_prototype_fields(&mut facts, flow, census);
        if flow.numbers.iter().any(Option::is_some) {
            facts.numbers.insert(id, flow.numbers.clone());
        }
    }
    facts
}

/// The call and construction targets of one function (`flow`): a method read's closed set (`candidates`), the
/// one function a callee names (`target`), and whether that is a guess (`guessed`).
fn record_calls(facts: &mut AotFacts, id: u32, flow: &FunctionFlow, census: &Census) {
    for call in flow
        .calls
        .iter()
        .filter(|call| call.target == flow::Target::Register)
    {
        if !call.construct
            && let Some(set) = census.candidates(call.callee)
        {
            facts
                .call_candidates
                .insert((id, call.pc), set.iter().copied().collect());
        }
        let Some(target) = census.target(call.callee) else {
            continue;
        };
        let guessed = census.guessed(call.callee);
        if call.construct {
            if !guessed {
                facts.construct_targets.insert((id, call.pc), target);
            }
        } else {
            record_plain_call(facts, id, call.pc, target, guessed);
        }
    }
}

/// The function the plain call at `pc` of function `id` always reaches, as a guess where `guessed`
/// (`AotFacts::guessed_calls`).
fn record_plain_call(facts: &mut AotFacts, id: u32, pc: u32, target: u32, guessed: bool) {
    facts.call_targets.insert((id, pc), target);
    if guessed {
        facts.guessed_calls.insert((id, pc));
    }
}

/// The names stored into a function's `prototype` (`AotFacts::prototype_fields`), each once, in code order.
fn record_prototype_fields(facts: &mut AotFacts, flow: &FunctionFlow, census: &Census) {
    for &(base, atom) in &flow.prototype_writes {
        let Some(owner) = census.prototype_owner(base) else {
            continue;
        };
        let fields = facts.prototype_fields.entry(owner).or_default();
        if !fields.contains(&atom) {
            fields.push(atom);
        }
    }
}

/// Resolves the method reads whose class the settled types found, over the flows of the settled pass.
fn resolve_class_reads(
    facts: &mut AotFacts,
    flows: &[FunctionFlow],
    found: &types::Types,
    census: &Census,
) {
    for (id, flow) in flows.iter().enumerate() {
        let id = id as u32;
        record_field_owners(facts, id, flow);
        if let value::Class::One { class, .. } = found.this_class(id) {
            facts.this_classes.insert(id, class);
        }
        record_class_call_targets(facts, id, flow, census);
    }
}

/// The class of each named field read or store the settled types name (`AotFacts::field_owners`).
fn record_field_owners(facts: &mut AotFacts, id: u32, flow: &FunctionFlow) {
    for (&pc, &class) in &flow.field_owners {
        if let value::Class::One { class, .. } = class {
            facts.field_owners.insert((id, pc), class);
        }
    }
}

/// The plain calls no earlier pass found a target for, resolved from the settled flow of their class.
fn record_class_call_targets(facts: &mut AotFacts, id: u32, flow: &FunctionFlow, census: &Census) {
    for call in flow
        .calls
        .iter()
        .filter(|call| call.target == flow::Target::Register && !call.construct)
    {
        if facts.call_targets.contains_key(&(id, call.pc)) {
            continue;
        }
        let Some(target) = census.target(call.callee) else {
            continue;
        };
        record_plain_call(facts, id, call.pc, target, census.guessed(call.callee));
        facts.call_candidates.remove(&(id, call.pc));
    }
}

/// A field's settled type: a field no write of reaches (`Type::NEVER` at the fixpoint) is one the analysis
/// sees no value of, so any value.
fn settled_field_type(ty: crate::typed_ir::Type) -> crate::typed_ir::Type {
    if ty == crate::typed_ir::Type::NEVER {
        crate::typed_ir::Type::ANY
    } else {
        ty
    }
}

/// The solve's trace on `AotLanes`: whether the types settled, and the parameter types and classes found.
fn trace_solve(program: &ResidualProgram, found: &types::Types, settled: bool) {
    if crate::trace::Channel::AotLanes.on() {
        trace_parameters(program, found, settled);
        trace_classes(program, found);
    }
}

fn trace_parameters(program: &ResidualProgram, found: &types::Types, settled: bool) {
    let name = |id: u32| {
        program
            .with_record(id as usize, |function| function.name)
            .and_then(|atom| program.atoms.get(atom as usize))
            .map_or("?", |name| name.as_ref())
    };
    eprintln!(
        "aot-lanes: types settled {settled}; parameters {:?}",
        found
            .parameter_types()
            .iter()
            .filter(|(_, types)| !types.is_empty())
            .map(|(id, types)| (name(*id), types))
            .collect::<Vec<_>>()
    );
}

fn trace_classes(program: &ResidualProgram, found: &types::Types) {
    let named = |atom: u32| {
        program
            .atoms
            .get(atom as usize)
            .map_or("?", |name| name.as_ref())
            .to_string()
    };
    eprintln!(
        "aot-lanes: classes {:?}",
        found
            .class_trace()
            .into_iter()
            .map(|(key, class)| (
                match key {
                    value::Key::Member(atom) => named(atom),
                    other => format!("{other:?}"),
                },
                class
            ))
            .collect::<Vec<_>>()
    );
}

/// The settled facts' trace on `AotLanes`: the field types, the any-type ratchet and the counts of each fact.
fn trace_facts(program: &ResidualProgram, world: World, facts: &AotFacts) {
    if crate::trace::Channel::AotLanes.on() {
        let named = |atom: &u32| {
            program
                .atoms
                .get(*atom as usize)
                .map_or("?", |name| name.as_ref())
        };
        eprintln!(
            "aot-lanes: field types {:?}",
            facts
                .field_types
                .iter()
                .map(|(atom, ty)| (named(atom), *ty))
                .collect::<Vec<_>>()
        );
        let (any, total) = facts.any_fields();
        eprintln!("aot-lanes: any fields {any} of {total}");
        eprintln!(
            "aot-lanes: closed world {world:?}: {} call targets ({} guessed), {} closed sets, {} constructions, {} field owners, {} this classes",
            facts.call_targets.len(),
            facts.guessed_calls.len(),
            facts.call_candidates.len(),
            facts.construct_targets.len(),
            facts.field_owners.len(),
            facts.this_classes.len()
        );
    }
}
