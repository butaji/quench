//! A forwarded or chain initializer's adds made on a receiver from the caches, without guest code.
use super::*;

/// The adds an initializing body (`ScriptCallTarget::initializes`) of `function` makes to
/// `this`, each the parameter its store names (`argument`) as a cached add that runs no guest
/// code, passed to `each` in order. `false` at the first add the caches do not answer: the
/// adds made so far are the body's own first stores of the same values, which an activation
/// of the body then makes again as stores, leaving the object as the activation alone would.
#[inline(always)]
pub(crate) fn add_initializer_fields_in_lane(
    vm: &mut Vm,
    code: &ResidualProgram,
    env: Value,
    this: Value,
    function: u32,
    argument: impl Fn(u16) -> Value,
    nested: impl FnMut(&mut Vm, &quench_runtime::bytecode::NestedConstruct) -> Option<Value>,
    each: impl FnMut(&quench_runtime::bytecode::InitializerStore, Value),
) -> bool {
    let Some(stores) = code
        .function(function as usize)
        .initializer_stores(&code.constants)
    else {
        return false;
    };
    add_stores_in_lane(vm, code, env, this, stores, argument, nested, each)
}

/// `add_initializer_fields_in_lane` of `stores`, a body's or a class chain's (`chain_stores`),
/// whose private fields' home the callee's closure environment `env` holds.
#[inline(always)]
pub(crate) fn add_stores_in_lane(
    vm: &mut Vm,
    code: &ResidualProgram,
    env: Value,
    this: Value,
    stores: &[quench_runtime::bytecode::InitializerStore],
    argument: impl Fn(u16) -> Value,
    mut nested: impl FnMut(&mut Vm, &quench_runtime::bytecode::NestedConstruct) -> Option<Value>,
    mut each: impl FnMut(&quench_runtime::bytecode::InitializerStore, Value),
) -> bool {
    // A body's private field stores (`InitializerStore::home`) add all or none
    // (`Vm::define_private_fields`): the body, activated after a partial add, would define an
    // added field again and throw. The home and every value are found before the first add.
    if let Some(capture) = stores.first().and_then(|store| store.home) {
        let home = super::nested::capture_value(vm, env, capture);
        let fields: Option<smallvec::SmallVec<[_; CONSTRUCT_PLAN_FIELDS]>> =
            stores.iter().map(|store| Some((store.atom, initializer_store_value(vm, store, &argument)?))).collect();
        let (Some(home), Some(fields)) = (home, fields) else { return false };
        let added = vm.define_private_fields(this, home, &fields);
        stores.iter().zip(fields).filter(|_| added).for_each(|(store, (_, value))| each(store, value));
        return added;
    }
    for store in stores {
        let value = match &store.value {
            quench_runtime::bytecode::InitializerValue::Construct(construct) => {
                nested(vm, construct)
            }
            _ => initializer_store_value(vm, store, &argument),
        };
        let Some(value) = value else {
            return false;
        };
        let added = vm.field_add_atom_eligible(store.atom)
            && vm.primary_field_add_hit(code, this, store.atom, value, store.site);
        if !added && !vm.held_field_write(this, store.atom, value) {
            return false;
        }
        each(store, value);
    }
    true
}
