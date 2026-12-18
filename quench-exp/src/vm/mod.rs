//! The virtual machine: the heap, the threaded interpreter and the builtins, behind the API the
//! QuenchCode and Lua front ends code against. (Stub bodies: the API is fixed first.)

use crate::proto::Proto;
use crate::tree::Tree;
use crate::value::{Value, TAG_BIGINT};

/// A native call's arguments: `n` values on the VM stack from `base`. A native writes its results
/// over them from `base` (`Vm::ret`) and returns how many it wrote.
#[derive(Clone, Copy, Debug)]
pub struct Args {
    pub base: usize,
    pub n: usize,
}

/// A builtin: Ok(number of results written at `args.base`) or Err(the Lua error value).
pub type NativeFn = fn(&mut Vm, Args) -> Result<usize, Value>;

pub struct Vm {
    /// Values Rust holds across calls that may collect: roots of the collector.
    pub registry: Vec<Value>,
}

impl Vm {
    pub fn new() -> Vm {
        Vm { registry: Vec::new() }
    }
    /// The main chunk of `proto`: a closure with no upvalues.
    pub fn load(&mut self, _proto: Box<Proto>) -> Value {
        todo!()
    }
    pub fn call(&mut self, _f: Value, _args: &[Value]) -> Result<Vec<Value>, Value> {
        todo!()
    }
    pub fn string(&mut self, _s: &[u8]) -> Value {
        todo!()
    }
    pub fn table(&mut self) -> Value {
        todo!()
    }
    /// Raw `t[k] = v`.
    pub fn set(&mut self, _t: Value, _k: Value, _v: Value) {
        todo!()
    }
    /// Raw `t[k]`.
    pub fn get(&mut self, _t: Value, _k: Value) -> Value {
        todo!()
    }
    /// A Node becomes `{tag, line, children...}`, a List an array table, Sym and Str strings.
    pub fn from_tree(&mut self, _t: &Tree) -> Value {
        todo!()
    }
    pub fn set_global(&mut self, _name: &str, _v: Value) {
        todo!()
    }
    pub fn register_native(&mut self, _name: &str, _f: NativeFn) {
        todo!()
    }
    /// A function value that calls the builtin `f`.
    pub fn native(&mut self, _f: NativeFn) -> Value {
        todo!()
    }
    /// The Lua integer `i`: unboxed when it fits in 48 bits (`Value::int`), else heap-boxed.
    pub fn int(&mut self, i: i64) -> Value {
        if Value::int_fits(i) { Value::int(i) } else { todo!("heap-boxed integers") }
    }
    /// The integer `v` holds, unboxed or heap-boxed; None when `v` is not an integer.
    pub fn int_of(&self, v: Value) -> Option<i64> {
        if v.is_int() {
            Some(v.as_int())
        } else if v.is(TAG_BIGINT) {
            todo!("heap-boxed integers")
        } else {
            None
        }
    }
    /// `tostring(v)`.
    pub fn print_value(&mut self, _v: Value) -> Vec<u8> {
        todo!()
    }
    /// Argument `i` of a native call (nil past the end).
    pub fn arg(&self, _a: Args, _i: usize) -> Value {
        todo!()
    }
    /// Writes a native call's results; returns their count.
    pub fn ret(&mut self, _a: Args, _vals: &[Value]) -> usize {
        todo!()
    }
    /// The bytes of a string value.
    pub fn str_bytes(&self, _v: Value) -> Option<&[u8]> {
        todo!()
    }
}

impl Default for Vm {
    fn default() -> Vm {
        Vm::new()
    }
}
