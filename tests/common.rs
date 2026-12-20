//! Helpers shared by the interpreter tests: run hand-assembled functions.

#![allow(dead_code)]

use ql::asm::Asm;
use ql::proto::Proto;
use ql::value::Value;
use ql::{Args, Vm};

/// Runs the main chunk `p` with `args`.
pub fn run(vm: &mut Vm, p: Box<Proto>, args: &[Value]) -> Result<Vec<Value>, Value> {
    // SAFETY: test prototypes and argument Values are built from this VM.
    let f = unsafe { vm.load_unchecked(p) };
    // SAFETY: `f` and `args` are live values owned by this VM.
    unsafe { vm.call_unchecked(f, args) }
}

pub fn ints(vs: &[Value]) -> Vec<i64> {
    vs.iter().map(|v| v.as_int()).collect()
}

pub fn text(vm: &mut Vm, v: Value) -> String {
    // SAFETY: tests pass values returned by this VM.
    String::from_utf8(unsafe { vm.print_value_unchecked(v) }).unwrap()
}

/// A native `error(v)`.
pub fn error(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    // SAFETY: `a` is the active native argument window.
    Err(unsafe { vm.arg_unchecked(a, 0) })
}

/// A native `next(t, k)`.
pub fn next(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    // SAFETY: `a` is the active native argument window.
    let (t, k) = unsafe { (vm.arg_unchecked(a, 0), vm.arg_unchecked(a, 1)) };
    // SAFETY: the arguments came from this VM, and the results are returned into the same window.
    Ok(match unsafe { vm.next_unchecked(t, k) }? {
        Some((k, v)) => unsafe { vm.ret_unchecked(a, &[k, v]) },
        None => unsafe { vm.ret_unchecked(a, &[Value::NIL]) },
    })
}

/// A native returning its arguments (multiple results).
pub fn echo(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    // SAFETY: `a` is the active native argument window.
    let vs: Vec<Value> = (0..a.len()).map(|i| unsafe { vm.arg_unchecked(a, i) }).collect();
    // SAFETY: the results came from this VM's active native arguments.
    Ok(unsafe { vm.ret_unchecked(a, &vs) })
}

/// A native `pcall(f, ...)` in place.
pub fn pcall(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    // SAFETY: `a` is the active native argument window.
    match unsafe { vm.call_at_unchecked(a.base(), a.len() - 1) } {
        Ok(n) => {
            let mut vs = vec![Value::TRUE];
            vs.extend((0..n).map(|i| unsafe { vm.stack_get_unchecked(a.base() + i) }));
            // SAFETY: results are the active call's stack values.
            Ok(unsafe { vm.ret_unchecked(a, &vs) })
        }
        // SAFETY: `e` is the error Value returned by this VM.
        Err(e) => Ok(unsafe { vm.ret_unchecked(a, &[Value::FALSE, e]) }),
    }
}

/// A native `setmetatable(t, m)`.
pub fn setmetatable(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    // SAFETY: `a` is the active native argument window.
    let (t, m) = unsafe { (vm.arg_unchecked(a, 0), vm.arg_unchecked(a, 1)) };
    // SAFETY: `t` and `m` came from the same active VM call.
    unsafe { vm.set_metatable_unchecked(t, m) };
    // SAFETY: `t` is a value from this VM's active arguments.
    Ok(unsafe { vm.ret_unchecked(a, &[t]) })
}

pub fn vm() -> Vm {
    let mut vm = Vm::new();
    // SAFETY: each callback only reads and returns values from its invoking VM.
    unsafe {
        vm.register_native_unchecked("error", error);
        vm.register_native_unchecked("next", next);
        vm.register_native_unchecked("echo", echo);
        vm.register_native_unchecked("pcall", pcall);
        vm.register_native_unchecked("setmetatable", setmetatable);
    }
    vm
}

/// A function body: `f(&mut asm, &mut vm)` then built.
pub fn func(vm: &mut Vm, regs: u8, f: impl FnOnce(&mut Asm, &mut Vm)) -> Box<Proto> {
    let mut a = Asm::new("t", regs);
    f(&mut a, vm);
    a.build()
}

/// The global `name`'s constant and a new site, for GetGlobal.
pub fn global(a: &mut Asm, vm: &mut Vm, name: &str) -> (i32, i32) {
    let k = a.k(vm.string(name.as_bytes()));
    (k, a.site())
}
