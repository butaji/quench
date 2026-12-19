//! The standard library's primitives: the small generic Rust functions QuenchCode's library
//! (`qc/lib/*.qc`) is written over. Each takes its argument values and returns one value; the
//! library's semantics (argument checks, defaults, results) live in QuenchCode.
//!
//! Each is declared once, by its `defprim` row in `qc/lib/prims.qc`: its QuenchCode name, kind,
//! parameters, Rust function and cost.

pub mod base;
pub mod error;
pub mod num;
pub mod string;
pub mod text;

use crate::value::Value;
use crate::vm::Vm;

pub type Res = Result<Value, Value>;

/// Argument `i` of a primitive's call (nil past the end).
#[inline(always)]
pub fn arg(a: &[Value], i: usize) -> Value {
    a.get(i).copied().unwrap_or(Value::NIL)
}

/// The integer argument `i`: primitives are called with the integers the library checked.
#[inline(always)]
pub fn int(vm: &mut Vm, a: &[Value], i: usize) -> i64 {
    match Vm::number(arg(a, i)) {
        Some(crate::vm::N::I(n)) => n,
        _ => unreachable_arg(vm, i),
    }
}

#[cold]
fn unreachable_arg(_vm: &mut Vm, i: usize) -> i64 {
    panic!("library primitive: argument {i} is not an integer")
}
