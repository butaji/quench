//! The reactive-fact registry: a write to a watched holder rebinds its dependents to their generic
//! versions; unwatched holders are unaffected.

use ql::Vm;
use ql::heap::{shape::Shape, table::Table};
use ql::value::Value;

fn pin(vm: &mut Vm, value: Value) -> Value {
    // SAFETY: the test pins values just created by or returned from this VM.
    unsafe { vm.root_forever_unchecked(value) };
    value
}

fn new_table(vm: &mut Vm) -> Value {
    let table = vm.table();
    pin(vm, table)
}

fn new_string(vm: &mut Vm, bytes: &[u8]) -> Value {
    let string = vm.string(bytes);
    pin(vm, string)
}

fn vm_set(vm: &mut Vm, table: Value, key: Value, value: Value) -> Result<(), Value> {
    // SAFETY: these are live values from this VM and the root scope protects them during mutation.
    unsafe { vm.with_roots_unchecked(&[table, key, value], |vm| vm.set_unchecked(table, key, value)) }
}

fn vm_get(vm: &mut Vm, table: Value, key: Value) -> Value {
    // SAFETY: these are live values from this VM; the result is pinned before it escapes the scope.
    let value = unsafe { vm.with_roots_unchecked(&[table, key], |vm| vm.get_unchecked(table, key)) };
    pin(vm, value)
}

fn vm_depend(vm: &mut Vm, holder: Value, target: Value, key: Value, generic: Value) -> Result<(), Value> {
    // SAFETY: all dependency values belong to this VM and are rooted during registration.
    unsafe { vm.with_roots_unchecked(&[holder, target, key, generic], |vm| vm.depend_unchecked(holder, target, key, generic)) }
}

fn vm_depend_slot(vm: &mut Vm, holder: Value, slot: Value, target: Value, key: Value, generic: Value) -> Result<(), Value> {
    // SAFETY: all dependency values belong to this VM and are rooted during registration.
    unsafe {
        vm.with_roots_unchecked(&[holder, slot, target, key, generic], |vm| {
            vm.depend_slot_unchecked(holder, slot, target, key, generic)
        })
    }
}

fn vm_set_metatable(vm: &mut Vm, table: Value, meta: Value) {
    // SAFETY: both tables were created in this VM and are pinned by the test helpers.
    unsafe { vm.set_metatable_unchecked(table, meta) }
}

fn vm_load(vm: &mut Vm, proto: Box<ql::proto::Proto>) -> Value {
    // SAFETY: the prototype's constants come from this VM and remain pinned during loading.
    let func = unsafe { vm.load_unchecked(proto) };
    pin(vm, func)
}

fn vm_call(vm: &mut Vm, func: Value, args: &[Value]) -> Result<Vec<Value>, Value> {
    // SAFETY: all input values belong to this VM and are rooted during the call.
    let mut roots = Vec::with_capacity(args.len() + 1);
    roots.push(func);
    roots.extend_from_slice(args);
    let results = unsafe { vm.with_roots_unchecked(&roots, |vm| vm.call_unchecked(func, args)) }?;
    for result in &results {
        pin(vm, *result);
    }
    Ok(results)
}

#[test]
fn write_to_holder_rebinds_dependent() {
    let mut vm = Vm::new();
    let (holder, target) = (new_table(&mut vm), new_table(&mut vm));
    let (pi, f) = (new_string(&mut vm, b"PI"), new_string(&mut vm, b"f"));
    let (residual, generic) = (Value::int(1), Value::int(2));
    // SAFETY: all table and string Values were allocated by `vm` and are live here.
    unsafe {
        vm.set_unchecked(holder, pi, Value::int(3)).unwrap();
        vm.set_unchecked(target, f, residual).unwrap();
        vm.depend_unchecked(holder, target, f, generic).unwrap();
        assert_eq!(vm.get_unchecked(target, f), residual);
        vm.set_unchecked(target, f, residual).unwrap();
        assert_eq!(vm.get_unchecked(target, f), residual, "a write to the target is not a write to the holder");
        vm.set_unchecked(holder, pi, Value::int(4)).unwrap();
        assert_eq!(vm.get_unchecked(target, f), generic);
        vm.set_unchecked(target, f, residual).unwrap();
        vm.set_unchecked(holder, pi, Value::int(5)).unwrap();
        assert_eq!(vm.get_unchecked(target, f), residual, "the dependent list was cleared");
    }
}

#[test]
fn slot_writes_retire_only_their_readers_and_propagate_through_rebinds() {
    let mut vm = Vm::new();
    let (source, middle, output) = (new_table(&mut vm), new_table(&mut vm), new_table(&mut vm));
    let (x, y, z) = (new_string(&mut vm, b"x"), new_string(&mut vm, b"y"), new_string(&mut vm, b"z"));
    let cached = Value::int(1);
    for (holder, target) in [(source, middle), (middle, output)] {
        for slot in [x, y] {
            vm_set(&mut vm, target, slot, cached).unwrap();
            vm_depend_slot(&mut vm, holder, slot, target, slot, Value::NIL).unwrap();
        }
    }
    vm_set(&mut vm, source, z, cached).unwrap();
    for t in [middle, output] {
        assert_eq!(vm_get(&mut vm, t, x), cached);
        assert_eq!(vm_get(&mut vm, t, y), cached);
    }
    vm_set(&mut vm, source, x, cached).unwrap();
    for t in [middle, output] {
        assert!(vm_get(&mut vm, t, x).is_nil());
        assert_eq!(vm_get(&mut vm, t, y), cached);
    }
    let meta = new_table(&mut vm);
    vm_set_metatable(&mut vm, source, meta);
    for t in [middle, output] {
        assert!(vm_get(&mut vm, t, y).is_nil());
    }
}

#[test]
fn broad_and_slot_readers_share_a_holder() {
    let mut vm = Vm::new();
    let (holder, target) = (new_table(&mut vm), new_table(&mut vm));
    let (slot, broad, narrow) = (new_string(&mut vm, b"slot"), new_string(&mut vm, b"broad"), new_string(&mut vm, b"narrow"));
    let cached = Value::int(1);
    vm_set(&mut vm, holder, slot, cached).unwrap();
    vm_set(&mut vm, target, broad, cached).unwrap();
    vm_set(&mut vm, target, narrow, cached).unwrap();
    vm_depend(&mut vm, holder, target, broad, Value::NIL).unwrap();
    vm_depend_slot(&mut vm, holder, slot, target, narrow, Value::NIL).unwrap();
    vm_set(&mut vm, holder, broad, cached).unwrap();
    assert!(vm_get(&mut vm, target, broad).is_nil());
    assert_eq!(vm_get(&mut vm, target, narrow), cached);
    vm_set(&mut vm, holder, slot, Value::NIL).unwrap();
    assert!(vm_get(&mut vm, target, narrow).is_nil());
}

#[test]
fn a_missing_field_selector_survives_collection() {
    let mut vm = Vm::new();
    let (holder, target) = (new_table(&mut vm), new_table(&mut vm));
    let key = new_string(&mut vm, b"result");
    let slot = new_string(&mut vm, b"not-yet-defined");
    vm_set(&mut vm, target, key, Value::int(1)).unwrap();
    vm_depend_slot(&mut vm, holder, slot, target, key, Value::NIL).unwrap();
    vm.collect();
    let added = new_string(&mut vm, b"not-yet-defined");
    assert_eq!(added, slot);
    vm_set(&mut vm, holder, added, Value::int(2)).unwrap();
    assert!(vm_get(&mut vm, target, key).is_nil());
}

#[test]
fn a_rebind_can_retire_another_slot_on_the_same_holder() {
    let mut vm = Vm::new();
    let (holder, output) = (new_table(&mut vm), new_table(&mut vm));
    let (x, y) = (new_string(&mut vm, b"x"), new_string(&mut vm, b"y"));
    let cached = Value::int(1);
    vm_set(&mut vm, holder, y, cached).unwrap();
    vm_set(&mut vm, output, x, cached).unwrap();
    vm_depend_slot(&mut vm, holder, x, holder, y, Value::NIL).unwrap();
    vm_depend_slot(&mut vm, holder, y, output, x, Value::NIL).unwrap();
    vm_set(&mut vm, holder, x, cached).unwrap();
    assert!(vm_get(&mut vm, holder, y).is_nil());
    assert!(vm_get(&mut vm, output, x).is_nil());
}

#[test]
fn warmed_field_store_respects_new_dependencies() {
    use ql::asm::Asm;
    use ql::op::Op::{Return0, SetField};

    let mut vm = Vm::new();
    let holder = new_table(&mut vm);
    let slot = new_string(&mut vm, b"field");
    vm_set(&mut vm, holder, slot, Value::int(0)).unwrap();
    let mut code = Asm::new("write", 2).params(2, false);
    let (key, site) = (code.k(slot), code.site());
    code.op(SetField, 0, key, 1, site);
    code.op(Return0, 0, 0, 0, 0);
    let write = vm_load(&mut vm, code.build());
    vm_call(&mut vm, write, &[holder, Value::int(1)]).unwrap();
    let target = new_table(&mut vm);
    vm_set(&mut vm, target, slot, Value::int(1)).unwrap();
    vm_depend_slot(&mut vm, holder, slot, target, slot, Value::NIL).unwrap();
    vm_call(&mut vm, write, &[holder, Value::int(2)]).unwrap();
    assert!(vm_get(&mut vm, target, slot).is_nil());
}

#[test]
fn rebind_widens_a_target_slot_for_the_generic_value_kind() {
    let mut vm = Vm::new();
    let (holder, target) = (new_table(&mut vm), new_table(&mut vm));
    let (fact, key) = (new_string(&mut vm, b"fact"), new_string(&mut vm, b"bound"));
    let generic = new_string(&mut vm, b"generic function");
    let specialized = Value::int(42);
    vm_set(&mut vm, target, key, specialized).unwrap();
    vm_depend(&mut vm, holder, target, key, generic).unwrap();

    vm_set(&mut vm, holder, fact, Value::TRUE).unwrap();

    assert_eq!(vm_get(&mut vm, target, key), generic);
    // SAFETY: target is a live table with just one key, in slot zero.
    let shape = unsafe { (*target.as_ptr::<Table>()).shape() };
    assert!(unsafe { Shape::fits(shape, 0, generic) });
    assert!(unsafe { Shape::fits(shape, 0, specialized) });
    let replacement = new_string(&mut vm, b"another generic function");
    vm_set(&mut vm, target, key, replacement).unwrap();
    assert_eq!(vm_get(&mut vm, target, key), replacement);
}
