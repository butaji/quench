//! The natives a compiled library module calls through the image's import table (`image::imports`,
//! group `qc.lib`): `(native-fn f)` makes a native from a closure, and `enter` runs it. The
//! standard library itself is the native one (`qc::native::stdlib`); no library is compiled from
//! source at run time.

use crate::vm::{Args, NativeFn, Vm};
use crate::value::Value;

/// The primitive that makes a closure a native, and the global table from each such native to
/// its closure.
const NATIVE_FN: &str = "native-fn";
const CLOSURES: &str = "lib%closures";

fn closures(vm: &mut Vm) -> Value {
    vm.get_global(CLOSURES)
}

/// A library native: calls its closure with its arguments, its results the closure's.
fn enter(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    // SAFETY: a native's function is in the slot below its arguments.
    let me = unsafe { *vm.slot(a.base - 1) };
    let (t, args) = (closures(vm), vm.args(a).to_vec());
    let f = vm.get(t, me);
    let r = vm.call(f, &args)?;
    Ok(vm.ret(a, &r))
}

/// `(native-fn f)`: a new native entering the closure `f`.
fn native_fn(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let f = vm.args(a).first().copied().unwrap_or(Value::NIL);
    let n = vm.heap.func_value(std::ptr::null(), Some(enter), 0);
    let t = closures(vm);
    vm.set(t, n, f)?;
    Ok(vm.ret(a, &[n]))
}

/// The library's own natives, for the image's imports.
pub(crate) const ENTRIES: &[(&str, NativeFn)] = &[("lib%enter", enter), (NATIVE_FN, native_fn)];
