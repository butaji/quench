//! The reactive-fact registry: a write to a watched holder rebinds its dependents to their generic
//! versions; unwatched holders are unaffected.

use ql::Vm;
use ql::heap::{shape::Shape, table::Table};
use ql::value::Value;

#[test]
fn write_to_holder_rebinds_dependent() {
    let mut vm = Vm::new();
    let (holder, target) = (vm.table(), vm.table());
    let (pi, f) = (vm.string(b"PI"), vm.string(b"f"));
    let (residual, generic) = (Value::int(1), Value::int(2));
    vm.set(holder, pi, Value::int(3)).unwrap();
    vm.set(target, f, residual).unwrap();
    vm.depend(holder, target, f, generic).unwrap();
    assert_eq!(vm.get(target, f), residual);
    vm.set(target, f, residual).unwrap();
    assert_eq!(vm.get(target, f), residual, "a write to the target is not a write to the holder");
    vm.set(holder, pi, Value::int(4)).unwrap();
    assert_eq!(vm.get(target, f), generic);
    vm.set(target, f, residual).unwrap();
    vm.set(holder, pi, Value::int(5)).unwrap();
    assert_eq!(vm.get(target, f), residual, "the dependent list was cleared");
}

#[test]
fn slot_writes_retire_only_their_readers_and_propagate_through_rebinds() {
    let mut vm = Vm::new();
    let (source, middle, output) = (vm.table(), vm.table(), vm.table());
    let (x, y, z) = (vm.string(b"x"), vm.string(b"y"), vm.string(b"z"));
    let cached = Value::int(1);
    for (holder, target) in [(source, middle), (middle, output)] {
        for slot in [x, y] {
            vm.set(target, slot, cached).unwrap();
            ql::qc::primitives::depend(&mut vm, &[holder, slot, target, slot, Value::NIL]).unwrap();
        }
    }
    vm.set(source, z, cached).unwrap();
    for t in [middle, output] {
        assert_eq!(vm.get(t, x), cached);
        assert_eq!(vm.get(t, y), cached);
    }
    vm.set(source, x, cached).unwrap();
    for t in [middle, output] {
        assert!(vm.get(t, x).is_nil());
        assert_eq!(vm.get(t, y), cached);
    }
    let meta = vm.table();
    vm.set_metatable(source, meta);
    for t in [middle, output] {
        assert!(vm.get(t, y).is_nil());
    }
}

#[test]
fn broad_and_slot_readers_share_a_holder() {
    let mut vm = Vm::new();
    let (holder, target) = (vm.table(), vm.table());
    let (slot, broad, narrow) = (vm.string(b"slot"), vm.string(b"broad"), vm.string(b"narrow"));
    let cached = Value::int(1);
    vm.set(holder, slot, cached).unwrap();
    vm.set(target, broad, cached).unwrap();
    vm.set(target, narrow, cached).unwrap();
    vm.depend(holder, target, broad, Value::NIL).unwrap();
    ql::qc::primitives::depend(&mut vm, &[holder, slot, target, narrow, Value::NIL]).unwrap();
    vm.set(holder, broad, cached).unwrap();
    assert!(vm.get(target, broad).is_nil());
    assert_eq!(vm.get(target, narrow), cached);
    vm.set(holder, slot, Value::NIL).unwrap();
    assert!(vm.get(target, narrow).is_nil());
}

#[test]
fn a_missing_field_selector_survives_collection() {
    let mut vm = Vm::new();
    let (holder, target) = (vm.table(), vm.table());
    vm.root_forever(holder);
    let key = vm.string(b"result");
    let slot = vm.string(b"not-yet-defined");
    vm.set(target, key, Value::int(1)).unwrap();
    vm.depend_slot(holder, slot, target, key, Value::NIL).unwrap();
    vm.collect();
    let added = vm.string(b"not-yet-defined");
    assert_eq!(added, slot);
    vm.set(holder, added, Value::int(2)).unwrap();
    assert!(vm.get(target, key).is_nil());
}

#[test]
fn a_rebind_can_retire_another_slot_on_the_same_holder() {
    let mut vm = Vm::new();
    let (holder, output) = (vm.table(), vm.table());
    let (x, y) = (vm.string(b"x"), vm.string(b"y"));
    let cached = Value::int(1);
    vm.set(holder, y, cached).unwrap();
    vm.set(output, x, cached).unwrap();
    vm.depend_slot(holder, x, holder, y, Value::NIL).unwrap();
    vm.depend_slot(holder, y, output, x, Value::NIL).unwrap();
    vm.set(holder, x, cached).unwrap();
    assert!(vm.get(holder, y).is_nil());
    assert!(vm.get(output, x).is_nil());
}

#[test]
fn warmed_field_store_respects_new_dependencies() {
    use ql::asm::Asm;
    use ql::op::Op::{Return0, SetField};

    let mut vm = Vm::new();
    let holder = vm.table();
    let slot = vm.string(b"field");
    vm.set(holder, slot, Value::int(0)).unwrap();
    let mut code = Asm::new("write", 2).params(2, false);
    let (key, site) = (code.k(slot), code.site());
    code.op(SetField, 0, key, 1, site);
    code.op(Return0, 0, 0, 0, 0);
    let write = vm.load(code.build());
    vm.root_forever(write);
    vm.call(write, &[holder, Value::int(1)]).unwrap();
    let target = vm.table();
    vm.set(target, slot, Value::int(1)).unwrap();
    vm.depend_slot(holder, slot, target, slot, Value::NIL).unwrap();
    vm.call(write, &[holder, Value::int(2)]).unwrap();
    assert!(vm.get(target, slot).is_nil());
}

#[test]
fn rebind_widens_a_target_slot_for_the_generic_value_kind() {
    let mut vm = Vm::new();
    let (holder, target) = (vm.table(), vm.table());
    let (fact, key) = (vm.string(b"fact"), vm.string(b"bound"));
    let generic = vm.string(b"generic function");
    let specialized = Value::int(42);
    vm.set(target, key, specialized).unwrap();
    vm.depend(holder, target, key, generic).unwrap();

    vm.set(holder, fact, Value::TRUE).unwrap();

    assert_eq!(vm.get(target, key), generic);
    // SAFETY: target is a live table with just one key, in slot zero.
    let shape = unsafe { (*target.as_ptr::<Table>()).shape() };
    assert!(unsafe { Shape::fits(shape, 0, generic) });
    assert!(unsafe { Shape::fits(shape, 0, specialized) });
    let replacement = vm.string(b"another generic function");
    vm.set(target, key, replacement).unwrap();
    assert_eq!(vm.get(target, key), replacement);
}
