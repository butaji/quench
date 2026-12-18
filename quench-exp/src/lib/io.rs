//! The `io` library's output: `io.write` and `io.stdout:write`. The VM buffers standard output
//! (`Vm::write`) and flushes it at exit; numbers are written as Lua writes them.

use super::args::{arg_error, number_of};
use super::{module, set_field, table_of};
use crate::num::{FLOAT_DIGITS, fmt_g, fmt_int};
use crate::value::Value;
use crate::vm::{Args, N, NativeFn, Vm};
use std::cell::Cell;

type Res = Result<usize, Value>;

pub(crate) const FUNCS: &[(&str, NativeFn)] = &[("write", write)];
pub(crate) const FILE_FUNCS: &[(&str, NativeFn)] = &[("write", file_write)];

thread_local! {
    /// The stdout file object, rooted in the registry for the life of the VM; `io.write` returns it.
    static STDOUT: Cell<Value> = const { Cell::new(Value::NIL) };
}

/// The stdout file's word, for an image (`image::words`).
pub fn stdout_word() -> u64 {
    STDOUT.with(Cell::get).0
}

pub fn set_stdout_word(w: u64) {
    STDOUT.with(|s| s.set(Value(w)));
}

pub fn open(vm: &mut Vm) {
    let file = table_of(vm, FILE_FUNCS);
    vm.registry.push(file);
    STDOUT.with(|s| s.set(file));
    let io = module(vm, "io", FUNCS);
    set_field(vm, io, "stdout", file);
}

fn write(vm: &mut Vm, a: Args) -> Res {
    write_args(vm, a, 0, "io.write")?;
    let f = STDOUT.with(Cell::get);
    Ok(vm.ret(a, &[f]))
}

/// `file:write(...)`: the first argument is the file itself.
fn file_write(vm: &mut Vm, a: Args) -> Res {
    write_args(vm, a, 1, "write")?;
    let f = vm.arg(a, 0);
    Ok(vm.ret(a, &[f]))
}

/// Writes arguments `first..` to standard output: strings as they are, numbers as Lua writes
/// them. An argument that is neither is an error, numbered from `first`.
fn write_args(vm: &mut Vm, a: Args, first: usize, name: &str) -> Result<(), Value> {
    let mut out = Vec::new();
    for i in first..a.n {
        let v = vm.arg(a, i);
        if !push_piece(vm, v, &mut out) {
            let msg = format!("string expected, got {}", crate::vm::type_name(v));
            return Err(arg_error(vm, i - first, name, &msg));
        }
    }
    vm.write(&out);
    Ok(())
}

/// Appends one argument's text to `out`; false when it is neither a string nor a number.
fn push_piece(vm: &Vm, v: Value, out: &mut Vec<u8>) -> bool {
    if let Some(bytes) = vm.str_bytes(v) {
        out.extend_from_slice(bytes);
        return true;
    }
    match number_of(v) {
        Some(N::I(i)) => fmt_int(i, out),
        Some(N::F(f)) => out.extend_from_slice(fmt_g(f, FLOAT_DIGITS, false, false).as_bytes()),
        None => return false,
    }
    true
}
