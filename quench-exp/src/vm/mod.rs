//! The virtual machine: the heap, the threaded interpreter and the builtins, behind the API the
//! QuenchCode and Lua front ends code against. (Stub bodies: the API is fixed first.)

use crate::proto::Proto;
use crate::tree::Tree;
use crate::value::Value;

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
    /// The function object for a native. The same `f` always yields the same value (`pairs` and
    /// the global `next` are one object, and `ipairs` returns one iterator); `register_native`
    /// goes through it too.
    pub fn native_value(&mut self, _f: NativeFn) -> Value {
        todo!()
    }
    /// The Lua integer `i`: unboxed when `Value::int_fits`, otherwise a BIGINT on the heap.
    pub fn integer(&mut self, _i: i64) -> Value {
        todo!()
    }
    /// `v` as an integer: an integer, or a float with an exact integer value (`lua_tointegerx`
    /// without string conversion).
    pub fn as_integer(&self, _v: Value) -> Option<i64> {
        todo!()
    }
    /// `luaL_where(level)`: "chunk:line: " of the function at `level`, where 1 is the Lua function
    /// that called the running native and 0 is the native itself. Empty when that frame has no
    /// line information (a native, or a level past the stack).
    pub fn where_at(&self, _level: usize) -> Vec<u8> {
        todo!()
    }
    /// The metatable of `v`; the string metatable for strings. Nil when there is none.
    pub fn metatable(&self, _v: Value) -> Value {
        todo!()
    }
    /// Sets the metatable of table `t`; nil clears it.
    pub fn set_metatable(&mut self, _t: Value, _mt: Value) {
        todo!()
    }
    /// `lua_rawlen`: the border of a table, or the byte length of a string.
    pub fn raw_len(&self, _v: Value) -> i64 {
        todo!()
    }
    /// `#v` through `__len` (`luaL_len`): an integer, or the error when the result is not one.
    /// Errors for a value with no length, e.g. "attempt to get length of a nil value".
    pub fn len(&mut self, _v: Value) -> Result<i64, Value> {
        todo!()
    }
    /// `t[k]` through `__index` (`lua_geti`/`lua_gettable`). Errors for a non-indexable `t`, e.g.
    /// "attempt to index a nil value".
    pub fn index(&mut self, _t: Value, _k: Value) -> Result<Value, Value> {
        todo!()
    }
    /// `t[k] = v` through `__newindex`. Errors for a non-indexable `t`, a nil key ("table index is
    /// nil") or a NaN key ("table index is NaN").
    pub fn set_index(&mut self, _t: Value, _k: Value, _v: Value) -> Result<(), Value> {
        todo!()
    }
    /// `next(t, k)` without metamethods: the entry after key `k` (`None` at the end). Errors with
    /// "invalid key to 'next'" when `k` is not a key of `t`.
    pub fn next(&mut self, _t: Value, _k: Value) -> Result<Option<(Value, Value)>, Value> {
        todo!()
    }
    /// `rawequal`: equality without metamethods (numbers by value, strings by bytes, others by
    /// identity).
    pub fn raw_equal(&self, _a: Value, _b: Value) -> bool {
        todo!()
    }
    /// `a < b` through `__lt` (`lua_lessthan`). Errors "attempt to compare ..." for incomparable
    /// values.
    pub fn less_than(&mut self, _a: Value, _b: Value) -> Result<bool, Value> {
        todo!()
    }
}

impl Default for Vm {
    fn default() -> Vm {
        Vm::new()
    }
}
