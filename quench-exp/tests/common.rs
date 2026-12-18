//! Helpers shared by the interpreter tests: run hand-assembled functions.

#![allow(dead_code)]

use ql::asm::Asm;
use ql::proto::Proto;
use ql::value::Value;
use ql::{Args, Vm};

/// Runs the main chunk `p` with `args`.
pub fn run(vm: &mut Vm, p: Box<Proto>, args: &[Value]) -> Result<Vec<Value>, Value> {
    let f = vm.load(p);
    vm.call(f, args)
}

pub fn ints(vs: &[Value]) -> Vec<i64> {
    vs.iter().map(|v| v.as_int()).collect()
}

pub fn text(vm: &mut Vm, v: Value) -> String {
    String::from_utf8(vm.print_value(v)).unwrap()
}

/// A native `error(v)`.
pub fn error(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    Err(vm.arg(a, 0))
}

/// A native `next(t, k)`.
pub fn next(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let (t, k) = (vm.arg(a, 0), vm.arg(a, 1));
    Ok(match vm.next(t, k)? {
        Some((k, v)) => vm.ret(a, &[k, v]),
        None => vm.ret(a, &[Value::NIL]),
    })
}

/// A native returning its arguments (multiple results).
pub fn echo(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let vs: Vec<Value> = (0..a.n).map(|i| vm.arg(a, i)).collect();
    Ok(vm.ret(a, &vs))
}

/// A native `pcall(f, ...)` in place.
pub fn pcall(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    match vm.call_at(a.base, a.n - 1) {
        Ok(n) => {
            let mut vs = vec![Value::TRUE];
            vs.extend((0..n).map(|i| vm.stack_get(a.base + i)));
            Ok(vm.ret(a, &vs))
        }
        Err(e) => Ok(vm.ret(a, &[Value::FALSE, e])),
    }
}

/// A native `setmetatable(t, m)`.
pub fn setmetatable(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let (t, m) = (vm.arg(a, 0), vm.arg(a, 1));
    vm.set_metatable(t, m);
    Ok(vm.ret(a, &[t]))
}

pub fn vm() -> Vm {
    let mut vm = Vm::new();
    vm.register_native("error", error);
    vm.register_native("next", next);
    vm.register_native("echo", echo);
    vm.register_native("pcall", pcall);
    vm.register_native("setmetatable", setmetatable);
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
