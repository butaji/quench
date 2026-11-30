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
mod fields;
mod flow;
mod gate;
mod host;
mod numbers;
mod scope;
mod solve;
mod truncation;
mod types;
mod value;
#[cfg(test)]
mod tests;

pub use truncation::truncated;

use std::collections::BTreeMap;

use crate::bytecode::ResidualProgram;
use crate::typed_ir::Representation;
pub use gate::World;
pub use host::HostOp;
pub use value::{Class, FixedArray};

/// The facts of one program.
#[derive(Default)]
pub struct AotFacts {
    /// `(function, pc)` of a plain call → the function it always calls, or, for a method read
    /// (`guessed_calls`), the one closure every store of its name writes.
    pub call_targets: BTreeMap<(u32, u32), u32>,
    /// The `call_targets` that are a method read's guess, not a proof: the receiver may hold another
    /// value of that name (a builtin's, a closure made again, a store through a computed key). Only a
    /// row that guards the callee it reaches takes one (`FunctionFacts::call_target`); one that drops
    /// the guard takes the proven ones only (`FunctionFacts::proven_call_target`).
    pub(crate) guessed_calls: std::collections::BTreeSet<(u32, u32)>,
    /// `(function, pc)` of a method call whose name the program stores two or more closures under → that closed set
    /// (`Census::candidates`), each a guess the call's records guard.
    pub(crate) call_candidates: BTreeMap<(u32, u32), Box<[u32]>>,
    /// `(function, pc)` of a construction (`new`) → the function it always constructs.
    pub construct_targets: BTreeMap<(u32, u32), u32>,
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
    /// Per constructed class, its closed field layout: the names its instance stores and their types.
    pub layouts: BTreeMap<u32, Vec<(u32, crate::typed_ir::Type)>>,
    /// Per array element class, the type its element stores write.
    pub element_types: BTreeMap<u32, crate::typed_ir::Type>,
    /// The fixed array a field holds: the element type its stores write and the length its
    /// allocation proved (`value::FixedArray`).
    pub arrays: BTreeMap<u32, value::FixedArray>,
    /// Per constructed class and instance field, the type its own stores of the name write
    /// (`Key::MemberOn`), before the name's stores on other classes join in.
    pub(crate) field_types_on: BTreeMap<(u32, u32), crate::typed_ir::Type>,
    /// Per constructed class and instance field, the class set its own stores write (`value::Class`).
    pub(crate) field_classes_on: BTreeMap<(u32, u32), value::Class>,
    /// Per field read/store site, the class set its owner may hold: one class or a proven closed set.
    pub(crate) field_classes: BTreeMap<(u32, u32), value::Class>,
    /// The call sites a known host operation answers (`host::Hosts`): proven, though no program
    /// function is their target.
    pub(crate) host_calls: BTreeMap<(u32, u32), HostOp>,
    /// Per constructed class and instance field, the fixed array its own stores write.
    pub(crate) arrays_on: BTreeMap<(u32, u32), value::FixedArray>,
    /// The field read/store sites the analysis saw, proven by `field_owners` or not.
    field_sites: usize,
    /// The register call/construction sites the analysis saw, proven by the target maps or not.
    call_sites: usize,
}

/// The closed-world audit of one program's facts: how many sites the analysis proved, and how
/// many it saw at all. A site is proven when a map above names its class, callee or construction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Audit {
    /// The register call sites (`Target::Register`, calls and constructions).
    pub call_sites: usize,
    /// The call sites a target, closed set or construction target names.
    pub proven_calls: usize,
    /// The named field read/store sites.
    pub field_sites: usize,
    /// The field sites whose owner class the solve proved.
    pub proven_fields: usize,
    /// The method calls whose receiver is a proven closed class set.
    pub closed_sets: usize,
    /// The call sites that are a method read's guess, not a proof.
    pub guessed_calls: usize,
    /// The constructions a class target names.
    pub constructions: usize,
    /// The functions whose `this` class the solve proved.
    pub this_classes: usize,
    /// The field names the program stores whose type is `any`.
    pub any_fields: usize,
    /// The field names the program stores at all.
    pub field_names: usize,
}

impl Audit {
    /// The call sites no target map names.
    pub fn unproven_calls(self) -> usize {
        self.call_sites.saturating_sub(self.proven_calls)
    }

    /// The field sites whose owner class the solve did not prove.
    pub fn unproven_fields(self) -> usize {
        self.field_sites.saturating_sub(self.proven_fields)
    }
}

impl AotFacts {
    /// The names stored into `function`'s `prototype`, each once, in the order the program's code
    /// first stores them (`AotFacts::prototype_fields`): a guess of its prototype's layout after
    /// `constructor`, which a loader checks against the object it finds (`aot_image::symbols`).
    pub fn prototype_fields(&self, function: u32) -> &[u32] {
        self.prototype_fields.get(&function).map_or(&[], |fields| fields.as_slice())
    }

    pub fn is_empty(&self) -> bool {
        self.call_targets.is_empty() && self.call_candidates.is_empty() && self.construct_targets.is_empty() && self.numbers.is_empty()
    }

    /// The type of the values every store of field `atom` writes (`types`): a guess of what its
    /// slots hold, which a tier holds as the slot's type under the slot's dependency, so a store of
    /// anything else retires the code. Any value where a store may write the name unseen.
    pub fn field_type(&self, atom: u32) -> crate::typed_ir::Type {
        self.field_types.get(&atom).copied().unwrap_or(crate::typed_ir::Type::ANY)
    }

    /// The closed layout of constructed class `class`: the names its instance stores, each with the
    /// type every store of the name writes.
    pub fn layout(&self, class: u32) -> &[(u32, crate::typed_ir::Type)] {
        self.layouts.get(&class).map_or(&[], |fields| fields.as_slice())
    }

    /// The type class `class`'s own stores of instance field `atom` write, where it stores one.
    pub fn field_type_on(&self, class: u32, atom: u32) -> Option<crate::typed_ir::Type> {
        self.field_types_on.get(&(class, atom)).copied()
    }

    /// The class set class `class`'s own stores of instance field `atom` write, where it stores one.
    pub fn field_class_on(&self, class: u32, atom: u32) -> Option<value::Class> {
        self.field_classes_on.get(&(class, atom)).copied()
    }

    /// The closed-set dispatch tables of `function`: each call PC whose receiver is a proven class
    /// set, with the body of every class's own method, sorted by class id.
    pub fn closed_call_sets(&self, function: u32) -> Vec<(u32, Vec<u32>)> {
        self.call_candidates.iter().filter(|((caller, _), _)| *caller == function)
            .map(|((_, pc), set)| (*pc, set.to_vec())).collect()
    }

    /// The type an array's element stores write, by its element class.
    pub fn element_type(&self, class: u32) -> crate::typed_ir::Type {
        self.element_types.get(&class).copied().unwrap_or(crate::typed_ir::Type::ANY)
    }

    /// The fixed array a field name holds (`arrays`), where every store of it writes one.
    pub fn array(&self, atom: u32) -> Option<value::FixedArray> {
        self.arrays.get(&atom).copied()
    }

    /// The fixed array class `class`'s own stores of instance field `atom` write.
    pub fn array_on(&self, class: u32, atom: u32) -> Option<value::FixedArray> {
        self.arrays_on.get(&(class, atom)).copied()
    }

    /// The class set the field read/store at `pc` of `function` reads or stores.
    pub fn field_class(&self, function: u32, pc: u32) -> Option<value::Class> {
        self.field_classes.get(&(function, pc)).copied()
    }

    /// Whether the call at `pc` of `function` is a known host operation.
    pub fn host_call(&self, function: u32, pc: u32) -> bool {
        self.host_calls.contains_key(&(function, pc))
    }

    /// The known host operation the call at `pc` of `function` is, where one answers it.
    pub fn host_operation(&self, function: u32, pc: u32) -> Option<HostOp> {
        self.host_calls.get(&(function, pc)).copied()
    }

    /// How many calls a known host operation answers.
    pub fn host_calls(&self) -> usize {
        self.host_calls.len()
    }

    /// The closed-world audit of these facts (`Audit`).
    pub fn audit(&self) -> Audit {
        let (any_fields, field_names) = self.any_fields();
        Audit {
            call_sites: self.call_sites,
            proven_calls: self.call_targets.len() + self.call_candidates.len() + self.construct_targets.len() + self.host_calls.len(),
            field_sites: self.field_sites,
            proven_fields: self.field_classes.len(),
            closed_sets: self.call_candidates.len(),
            guessed_calls: self.guessed_calls.len(),
            constructions: self.construct_targets.len(),
            this_classes: self.this_classes.len(),
            any_fields,
            field_names,
        }
    }

    /// The Any ratchet: how many field names the program stores whose type is `any`, and how many
    /// field names it stores at all (`field_types`). A proof that sharpens a field's type lowers the
    /// first count, so it can only fall as the solve and the lowerings sharpen the types.
    pub fn any_fields(&self) -> (usize, usize) {
        let any = self.field_types.values().filter(|ty| **ty == crate::typed_ir::Type::ANY).count();
        (any, self.field_types.len())
    }

    /// The functions some construction (`new`) always constructs.
    pub fn constructed_functions(&self) -> std::collections::BTreeSet<u32> {
        self.construct_targets.values().copied().collect()
    }

    /// The facts of function `function`, for its lowering.
    pub fn function_facts(&self, function: u32) -> FunctionFacts<'_> {
        FunctionFacts { facts: self, function }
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
        self.call_target(pc).filter(|_| !self.facts.guessed_calls.contains(&(self.function, pc)))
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
        self.facts.construct_targets.get(&(self.function, pc)).copied()
    }

    /// Per register, the Number representation it always holds.
    pub fn numbers(&self) -> Option<&'a [Option<Representation>]> {
        self.facts.numbers.get(&self.function).map(|numbers| &**numbers)
    }
}

/// The method name and `instance` bit of a callee origin, for a closed-set dispatch.
pub(super) fn method_site(origin: Option<value::Origin>) -> Option<(u32, bool)> {
    match origin? {
        value::Origin::Member(atom) => Some((atom, true)),
        value::Origin::MemberOn { atom, instance, .. } => Some((atom, instance)),
        _ => None,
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
    solve::analyze(program, world)
}
