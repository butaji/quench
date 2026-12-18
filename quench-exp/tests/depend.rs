//! The reactive-fact registry: a write to a watched holder rebinds its dependents to their generic
//! versions; unwatched holders are unaffected.

use ql::Vm;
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
