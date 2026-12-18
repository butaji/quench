//! The base and table libraries, as natives over the VM API. Argument indices are 0-based
//! (`Vm::arg`); error messages number them from 1, as Lua does.

pub mod args;
pub mod base;
pub mod sort;
pub mod table;

use crate::value::{Value, TAG_BIGINT, TAG_FUNC, TAG_STR, TAG_TABLE};
use crate::vm::{NativeFn, Vm};

/// Opens the base and table libraries into the VM's globals.
pub fn open(vm: &mut Vm) {
    base::open(vm);
    table::open(vm);
}

/// `luaL_where` level of the Lua code that called the running native.
pub const CALLER: usize = 1;

/// Whether `v` is a Lua number (an unboxed or a heap integer, or a float).
pub fn is_number(v: Value) -> bool {
    v.is_float() || v.is_int() || v.is(TAG_BIGINT)
}

/// The name `type` reports for `v`.
pub fn type_name(v: Value) -> &'static str {
    if v.is_nil() {
        "nil"
    } else if v == Value::TRUE || v == Value::FALSE {
        "boolean"
    } else if is_number(v) {
        "number"
    } else if v.is(TAG_STR) {
        "string"
    } else if v.is(TAG_TABLE) {
        "table"
    } else if v.is(TAG_FUNC) {
        "function"
    } else {
        "userdata"
    }
}

/// Registers the native `f` as field `name` of table `t`.
pub fn set_field_fn(vm: &mut Vm, t: Value, name: &str, f: NativeFn) {
    let func = vm.native_value(f);
    let key = vm.string(name.as_bytes());
    vm.set(t, key, func);
}

/// `t[i]` through metamethods, with an integer key.
pub fn geti(vm: &mut Vm, t: Value, i: i64) -> Result<Value, Value> {
    let k = vm.integer(i);
    vm.index(t, k)
}

/// `t[i] = v` through metamethods, with an integer key.
pub fn seti(vm: &mut Vm, t: Value, i: i64, v: Value) -> Result<(), Value> {
    let k = vm.integer(i);
    vm.set_index(t, k, v)
}

/// The metafield `name` of `v`'s metatable (a raw read), nil when there is none.
pub fn metafield(vm: &mut Vm, v: Value, name: &str) -> Value {
    let mt = vm.metatable(v);
    if mt.is_nil() {
        return Value::NIL;
    }
    let key = vm.string(name.as_bytes());
    vm.get(mt, key)
}

/// An error value with the caller's position prefixed (`luaL_error`).
pub fn lib_error(vm: &mut Vm, msg: &str) -> Value {
    let mut bytes = vm.where_at(CALLER);
    bytes.extend_from_slice(msg.as_bytes());
    vm.string(&bytes)
}

/// "bad argument #i to 'f' (msg)" for the 0-based argument `i`.
pub fn arg_error(vm: &mut Vm, i: usize, f: &str, msg: &str) -> Value {
    lib_error(vm, &format!("bad argument #{} to '{}' ({})", i + 1, f, msg))
}
