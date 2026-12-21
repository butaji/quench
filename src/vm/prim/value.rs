//! Value prims: the option a guard over an option already holds (the rest are generated: src/vm/prims_gen.rs).

/// An option as it is: the guard over a value that is already an option.
#[inline(always)]
pub(crate) fn some<T>(o: Option<T>) -> Option<T> {
    o
}


use crate::qc::vm_heap::kind;
use crate::value::Value;
use crate::vm::Vm;

/// `(kind v)`: the value's QuenchCode kind name, as its interned string value.
#[inline(always)]
pub(crate) extern "rust-preserve-none" fn kind_of(vm: &mut Vm, v: Value) -> Value {
    vm.name_value(kind(v))
}
