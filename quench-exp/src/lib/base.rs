//! The base library's protected calls: `pcall` and `xpcall` need the VM's in-place call. The rest of
//! the library is QuenchCode (`qc/lib/base.qc`).

use super::args::{check_any, check_function};
use crate::value::Value;
use crate::vm::{Args, NativeFn, Vm};

const FUNCTIONS: &[(&str, NativeFn)] = &[("pcall", pcall), ("xpcall", xpcall)];

pub fn open(vm: &mut Vm) {
    for &(name, f) in FUNCTIONS {
        vm.register_native(name, f);
    }
    let version = vm.string(b"Lua 5.4");
    vm.set_global("_VERSION", version);
}

/// `xpcall(f, msgh, ...)`: `pcall`, where an error value goes through the handler `msgh` first and
/// its result is the error value returned.
fn xpcall(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let f = check_any(vm, a, 0, "xpcall")?;
    let handler = check_function(vm, a, 1, "xpcall")?;
    let rest: Vec<Value> = (2..a.n).map(|i| vm.arg(a, i)).collect();
    let out = match vm.call(f, &rest) {
        Ok(vals) => std::iter::once(Value::TRUE).chain(vals).collect(),
        Err(e) => {
            vm.registry.push(e);
            let handled = vm.call(handler, &[e]);
            vm.registry.pop();
            let e = handled.map(|r| r.first().copied().unwrap_or(Value::NIL)).unwrap_or_else(|h| h);
            vec![Value::FALSE, e]
        }
    };
    Ok(vm.ret(a, &out))
}

/// `pcall(f, ...)`: `true` and f's results, or `false` and the error value. f runs in place, its
/// results landing just above the `true`.
fn pcall(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    check_any(vm, a, 0, "pcall")?;
    match vm.call_at(a.base, a.n - 1) {
        Ok(n) => Ok(vm.ret_flagged(a, n)),
        Err(e) => Ok(vm.ret(a, &[Value::FALSE, e])),
    }
}
