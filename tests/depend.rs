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
