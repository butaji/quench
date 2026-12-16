//! # Name resolution entry points
//!
//! By-name reads walk one chain, the layers `locate_name` searches in order: `with` objects
//! (`find_with_binding`), then the static layers (`resolve_name_source`: dynamic bindings,
//! named bindings, locals, global lexicals, outer static owner, active global lexical). The
//! shared walk is `locate_name` / `locate_name_without_with` (location) followed by
//! `read_name_location` (value); the entries below differ only in what they do with it.
//!
//! - `load_name`: value of a by-name read; unresolvable global throws `ReferenceError`.
//! - `load_name_call`: value and the `with` object it came from (the call's `this`); throws like `load_name`.
//! - `load_name_typeof`: `load_name_call` with unresolvable globals read as `undefined`.
//! - `locate_name`: the core; the `with` object if one holds the name, else the static location. Runs guest code only for `with` has/unscopables.
//! - `locate_name_without_with`: the core minus `with`; intrinsics first, then `resolve_name_source`.
//! - `resolve_name_source` (name_scope.rs): static layers only, returns a `NameLocation`, never reads or throws.
//! - `read_name_location`: the read each location implies (TDZ via `checked_binding_read`, global `ReferenceError`/`undefined`).
//! - `load_resolved_name`: value of a reference from `resolve_name`; strict unresolvable throws.
//! - `resolve_name` / `resolve_name_reference`: ResolveName, producing the reference base (object, sentinel or `UNRESOLVABLE_NAME_REFERENCE`); no read.
//! - `has_name_binding`: boolean existence for strict ResolveName; only guest `has` traps can run.
//! - `name_binding`: the static `EvalBinding` the caller's metadata or capture chain declares; no value, no guest code.
//! - `dynamic_binding_slot_in` / `dynamic_binding_in` / `dynamic_binding`: the dynamic record binding (own or outer) as a slot or value.
//! - `outer_dynamic_binding` / `outer_dynamic_binding_in`: the owning environment and index of an outer dynamic binding.
//! - `outer_environment_binding`: the static slot of an enclosing environment that declares the name.
//! - `with_objects_before_binding`, `find_with_binding`, `first_with_binding`, `plain_first_with_binding`, `with_binding`: the `with` objects in scope before the binding, and their has test.
//! - `store_name`: PutValue by name; creates a sloppy global property when nothing binds the name. `store_resolved_name` does the same for a resolved reference.
//! - `store_with_binding`, `store_outer_dynamic_binding`, `store_direct_eval_var_binding`, `store_catch_binding`: the write-side layers of the same chain.
//! - `direct_eval_variable_caller`, `direct_eval_catch_binding`, `direct_eval_var_binding`: a sloppy direct eval's variable scope and Annex B catch bindings.
//! - `delete_environment_binding`: `delete name`; returns `None` where no layer declares it.
//! - `lexical_this_owner`, `check_super_call`: the `this` binding, stored under the reserved lexical-this atom.
//! - `load_global_object_name`, `has_global_object_binding`, `load_global_lexical_binding`, `store_global_lexical_assignment`: the global object and global lexical ends of the chain.
//! - `dispatch_fast::lane_name_resolution`: a JIT lane's compile-time classifier (global, intrinsic, or general); it reads no bindings and does not walk the chain.
//!
//! Not merged into the core on purpose: the write paths (`store_name`, `store_resolved_name`)
//! interleave PutValue ordering, mapped arguments and `with` side effects that a read does not
//! have; `resolve_name` produces a reference, not a value, so its result is not a location to read.

use super::caller_view::CallerView;
use super::name_scope::{DynamicSlot, NameLocation};
use super::property_key::PropertyKey;
use super::*;

mod binding_access;
mod binding_slots;
mod capture_chain;
mod direct_eval;
mod dynamic_scope;
mod global_bindings;
mod name_loads;
mod name_resolution;
mod name_stores;
mod this_binding;
mod with_scope;

// ResolveName bases are objects; this primitive preserves an unresolvable
// Reference without allocating or rejecting it before the RHS executes.
const UNRESOLVABLE_NAME_REFERENCE: Value = Value::UNDEFINED;
// A realm lexical binding is selected before the RHS. Its declarative owner
// cannot be replaced by a new object property or a binding created by the RHS.
// ResolveName's other bases are objects, so null names this allocation-free base.
const GLOBAL_LEXICAL_NAME_REFERENCE: Value = Value::NULL;

/// The facts one by-name lookup of `atom` from `caller` consults under more than one rule:
/// the caller's static binding for the name (`Vm::name_binding`) and the outer environment
/// that statically declares it (`Vm::outer_environment_binding` from the caller's captured
/// parent). Each is found on first use and stays valid for the lookup, which runs no guest
/// code between consulting them.
pub(super) struct NameLookup<'a> {
    caller: &'a dyn CallerView,
    atom: Atom,
    named: std::cell::OnceCell<Option<crate::bytecode::EvalBinding>>,
    static_owner: std::cell::OnceCell<Option<(Value, usize)>>,
}

impl<'a> NameLookup<'a> {
    pub(super) fn new(caller: &'a dyn CallerView, atom: Atom) -> Self {
        Self {
            caller,
            atom,
            named: std::cell::OnceCell::new(),
            static_owner: std::cell::OnceCell::new(),
        }
    }

    pub(super) fn named(&self, vm: &Vm) -> Option<crate::bytecode::EvalBinding> {
        *self
            .named
            .get_or_init(|| vm.name_binding(self.caller, self.atom))
    }

    pub(super) fn static_owner(&self, vm: &Vm) -> Option<(Value, usize)> {
        *self.static_owner.get_or_init(|| {
            vm.outer_environment_binding(vm.captured_parent_environment(self.caller), self.atom)
        })
    }
}

/// Whether a store to `slot` of an environment of `function` with `scope` is a plain slot
/// write in `program`: not the root's, a function-less layer's or another program's, nor a
/// self binding or a mapped arguments parameter, which the general store handles.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn environment_admits_direct_store(
    p: &ResidualProgram,
    program: super::ProgramId,
    function: u32,
    scope: crate::heap::ScopeView<'_>,
    slot: u16,
) -> bool {
    let slot = usize::from(slot);
    direct_store_owner(p, program, function, scope).is_some_and(|owner| {
        !owner.is_self_binding_slot(slot)
            && super::arguments::mapped_arguments_slot(owner, slot).is_none()
    })
}

/// Whether a store to `slot` of a root environment of `function` with `scope` is a plain
/// slot write in `program`: the root of `program` itself, whose slot holds its binding
/// (`RootSlotRule::Binding`), as a module's top-level `let` does; no global var, global
/// lexical or import projection reads through it. The slot's marker of an uninitialized
/// binding still sends the store to the general path.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn root_binding_store(
    programs: &super::program_store::ProgramStore,
    program: super::ProgramId,
    function: u32,
    scope: crate::heap::ScopeView<'_>,
    slot: u16,
) -> bool {
    function == super::ROOT_FUNCTION_ID
        && scope.program() == Some(program.raw())
        && programs.root_slot(program, slot) == crate::bytecode::RootSlotRule::Binding
}

/// Whether a store to any captured slot of `owner`'s environment is the whole write: no slot
/// is its own name's binding (`Function::self_binding_slot`) or a parameter a mapped
/// `arguments` object aliases. A mapped object aliases every parameter or none, so parameter 0
/// answers for all of them.
fn owner_admits_every_direct_store(owner: &crate::bytecode::Function) -> bool {
    owner.self_binding_slot.is_none()
        && (owner.params == 0 || super::arguments::mapped_arguments_slot(owner, 0).is_none())
}

/// Whether a store to any slot of an environment of `function` with `scope` is the whole write
/// in `program`, a fact of the environment's function and program alone: a function
/// environment of `program` (`direct_store_owner`), or the root of `program` whose every slot
/// is its binding (`ProgramStore::root_slots_are_bindings`, as an import-free module's), whose
/// owner aliases none of its slots (`owner_admits_every_direct_store`). Its holders decide it
/// once, when they take the environment's dense slots (`dispatch_fast::CAPTURE_STORES`).
pub fn environment_admits_every_direct_store(
    p: &ResidualProgram,
    programs: &super::program_store::ProgramStore,
    program: super::ProgramId,
    function: u32,
    scope: crate::heap::ScopeView<'_>,
) -> bool {
    let owner = if function == super::ROOT_FUNCTION_ID {
        (scope.program() == Some(program.raw()) && programs.root_slots_are_bindings(program))
            .then(|| p.function_get(function as usize))
            .flatten()
    } else {
        direct_store_owner(p, program, function, scope)
    };
    owner.is_some_and(owner_admits_every_direct_store)
}

/// The function owning an environment of `function` with `scope` whose slots
/// `environment_admits_direct_store` may admit: not the root's, a function-less layer's or
/// another program's.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn direct_store_owner<'p>(
    p: &'p ResidualProgram,
    program: super::ProgramId,
    function: u32,
    scope: crate::heap::ScopeView<'_>,
) -> Option<&'p crate::bytecode::Function> {
    if function == super::ROOT_FUNCTION_ID
        || function == u32::MAX
        || scope.program().is_some_and(|owner| owner != program.raw())
    {
        return None;
    }
    // Read on demand: an environment restored from a startup snapshot can outlive its
    // function's record in this process.
    p.function_get(function as usize)
}

/// The odd multiplier that spreads walk depths across the `Vm::capture_walks` entries: about
/// half the table, so consecutive depths land far apart.
const DEPTH_SPREAD: usize = CAPTURE_WALKS / 2 + 1;

/// The `Vm::capture_walks` entry a walk from `env` to `depth` uses.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn capture_walk_index(env: Value, depth: u16) -> Option<usize> {
    Some((env.heap_index()? as usize ^ (usize::from(depth) * DEPTH_SPREAD)) & (CAPTURE_WALKS - 1))
}
