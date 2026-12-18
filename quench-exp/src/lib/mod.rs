//! The standard libraries a Lua program reaches: `math`, `os` and `io`. Each module's `open`
//! installs its table as a global; `open_all` installs them all. The argument readers are in
//! `args`; the number conversions and error texts are the VM's.

pub mod args;
pub mod io;
pub mod math;
pub mod os;
pub mod random;

use crate::value::Value;
use crate::vm::{NativeFn, Vm};

/// Installs every library (the VM's constructor calls this).
pub fn open_all(vm: &mut Vm) {
    math::open(vm);
    os::open(vm);
    io::open(vm);
}

/// A new table whose fields are the natives `funcs`. Values Rust holds while it is built are
/// rooted in the registry until it is complete.
pub fn table_of(vm: &mut Vm, funcs: &[(&str, NativeFn)]) -> Value {
    let mark = vm.registry.len();
    let t = vm.table();
    vm.registry.push(t);
    for &(key, f) in funcs {
        let k = vm.string(key.as_bytes());
        vm.registry.push(k);
        let v = vm.native(f);
        vm.registry.push(v);
        vm.set(t, k, v).expect("library keys are strings");
    }
    vm.registry.truncate(mark);
    t
}

/// `table_of`, set as the global `name`.
pub fn module(vm: &mut Vm, name: &str, funcs: &[(&str, NativeFn)]) -> Value {
    let t = table_of(vm, funcs);
    vm.set_global(name, t);
    t
}

/// Sets field `key` of the table `t` to `v`.
pub fn set_field(vm: &mut Vm, t: Value, key: &str, v: Value) {
    let k = vm.string(key.as_bytes());
    vm.set(t, k, v).expect("library keys are strings");
}
