//! The standard libraries (base, table, math, os, io), as natives over the VM API. Argument indices are 0-based
//! (`Vm::arg`); error messages number them from 1, as Lua does.

pub(crate) mod args;
pub(crate) mod base;
pub(crate) mod format;
pub(crate) mod io;
pub(crate) mod math;
pub(crate) mod os;
pub mod pattern;
pub(crate) mod prim;
pub mod printf;
pub(crate) mod random;
pub(crate) mod string;
pub(crate) mod strmatch;

use crate::value::Value;
use crate::vm::{N, NativeFn, Vm, type_name};

/// Opens every library into the VM's globals.
pub fn open_all(vm: &mut Vm) {
    base::open(vm);
    string::open(vm);
    math::open(vm);
    os::open(vm);
    io::open(vm);
    crate::qc::native::stdlib::open(vm);
}

/// A native whose name starts with this belongs to the library, not to Lua's globals (an iterator
/// `ipairs` returns).
const INTERNAL: char = '%';

/// Registers natives by qualified name (`register_value`).
pub(crate) fn register(vm: &mut Vm, natives: &[(&str, NativeFn)]) {
    for &(name, f) in natives {
        let v = vm.native(f);
        register_value(vm, name, v);
    }
}

/// Registers raw native callbacks by qualified name.
///
/// # Safety
/// Each callback must only return heap Values owned by the invoking VM, and must obey that VM's
/// rooting rules for every Value it keeps across a call that can collect.
pub unsafe fn register_unchecked(vm: &mut Vm, natives: &[(&str, NativeFn)]) {
    register(vm, natives);
}

/// Sets the library function `name` to `v`: `"lib.f"` is field `f` of the global table `lib`
/// (made when absent), a name without a dot a global, an `INTERNAL` name none.
pub(crate) fn register_value(vm: &mut Vm, name: &str, v: Value) {
    if name.starts_with(INTERNAL) {
        return;
    }
    let Some((lib, field)) = name.split_once('.') else {
        return vm.set_global(name, v);
    };
    let mut t = vm.get_global(lib);
    if t.is_nil() {
        t = vm.table();
        vm.set_global(lib, t);
    }
    set_field(vm, t, field, v);
}

/// Registers a raw Value by qualified name.
///
/// # Safety
/// Any heap pointer in `v` must be live and owned by `vm`. If it can be collected while stored,
/// it must be reachable from a root.
pub unsafe fn register_value_unchecked(vm: &mut Vm, name: &str, v: Value) {
    register_value(vm, name, v);
}

/// `luaL_where` level of the Lua code that called the running native.
pub const CALLER: usize = 1;

/// Registers the native `f` as field `name` of table `t`.
pub(crate) fn set_field_fn(vm: &mut Vm, t: Value, name: &str, f: NativeFn) {
    let func = vm.native(f);
    set_field(vm, t, name, func);
}

/// Registers a raw native callback as field `name` of table `t`.
///
/// # Safety
/// `t` must be a live table owned by `vm`. The callback must return only Values owned by the
/// invoking VM and obey its rooting rules.
pub unsafe fn set_field_fn_unchecked(vm: &mut Vm, t: Value, name: &str, f: NativeFn) {
    set_field_fn(vm, t, name, f);
}

/// A new table whose fields are the natives `funcs`. Values Rust holds while it is built are
/// rooted in a scope until it is complete; the table itself is returned unrooted.
pub(crate) fn table_of(vm: &mut Vm, funcs: &[(&str, NativeFn)]) -> Value {
    vm.rooted(|vm, roots| {
        let t = vm.table();
        let t = roots.push(vm, t);
        for &(key, f) in funcs {
            let k = vm.string(key.as_bytes());
            let k = roots.push(vm, k);
            let v = vm.native(f);
            let v = roots.push(vm, v);
            vm.set(t, k, v).expect("library keys are strings");
        }
        t
    })
}

/// Builds a table from raw native callbacks.
///
/// # Safety
/// Each callback must only return heap Values owned by the invoking VM, and must obey its rooting
/// rules. The returned table is live in `vm` and must be rooted before a collection if retained.
pub unsafe fn table_of_unchecked(vm: &mut Vm, funcs: &[(&str, NativeFn)]) -> Value {
    table_of(vm, funcs)
}

/// `table_of`, set as the global `name`.
pub(crate) fn module(vm: &mut Vm, name: &str, funcs: &[(&str, NativeFn)]) -> Value {
    let t = table_of(vm, funcs);
    vm.set_global(name, t);
    t
}

/// Builds and registers a module table from raw native callbacks.
///
/// # Safety
/// Each callback must only return heap Values owned by the invoking VM, and must obey its rooting
/// rules.
pub unsafe fn module_unchecked(vm: &mut Vm, name: &str, funcs: &[(&str, NativeFn)]) -> Value {
    module(vm, name, funcs)
}

/// Sets field `key` of the table `t` to `v`.
pub(crate) fn set_field(vm: &mut Vm, t: Value, key: &str, v: Value) {
    let k = vm.string(key.as_bytes());
    vm.set(t, k, v).expect("library keys are strings");
}

/// Sets a field using raw table and value pointers.
///
/// # Safety
/// Any heap pointer in `t` and `v` must be live and owned by `vm`. `t` must be a table.
pub unsafe fn set_field_unchecked(vm: &mut Vm, t: Value, key: &str, v: Value) {
    set_field(vm, t, key, v);
}

/// `t[i]` through metamethods, with an integer key.
pub(crate) fn geti(vm: &mut Vm, t: Value, i: i64) -> Result<Value, Value> {
    let k = vm.int(i);
    vm.index_value(t, k)
}

/// Reads an integer-keyed field through table metamethods from a raw table Value.
///
/// # Safety
/// Any heap pointer in `t` must be live and owned by `vm`.
pub unsafe fn geti_unchecked(vm: &mut Vm, t: Value, i: i64) -> Result<Value, Value> {
    geti(vm, t, i)
}

/// `t[i] = v` through metamethods, with an integer key.
pub(crate) fn seti(vm: &mut Vm, t: Value, i: i64, v: Value) -> Result<(), Value> {
    let k = vm.int(i);
    vm.newindex_value(t, k, v)
}

/// Writes an integer-keyed field through table metamethods using raw Values.
///
/// # Safety
/// Any heap pointer in `t` and `v` must be live and owned by `vm`.
pub unsafe fn seti_unchecked(vm: &mut Vm, t: Value, i: i64, v: Value) -> Result<(), Value> {
    seti(vm, t, i, v)
}
/// `#v` through `__len` (`luaL_len`): an integer length, or the error for a value with none.
pub(crate) fn len_of(vm: &mut Vm, v: Value) -> Result<i64, Value> {
    let hook = vm.metafield(v, "__len");
    if !hook.is_nil() {
        let r = vm.call(hook, &[v])?;
        return match r.first().and_then(|&n| Vm::number(n)) {
            Some(N::I(i)) => Ok(i),
            _ => Err(lib_error(vm, "object length is not an integer")),
        };
    }
    match vm.raw_len(v) {
        Some(n) => Ok(n as i64),
        None => {
            let msg = format!("attempt to get length of a {} value", type_name(v));
            Err(vm.error_msg(&msg))
        }
    }
}

/// Gets the length of a raw Value through `__len`.
///
/// # Safety
/// Any heap pointer in `v` must be live and owned by `vm`.
pub unsafe fn len_of_unchecked(vm: &mut Vm, v: Value) -> Result<i64, Value> {
    len_of(vm, v)
}

/// An error value with the caller's position prefixed (`luaL_error`).
pub fn lib_error(vm: &mut Vm, msg: &str) -> Value {
    let text = format!("{}{}", vm.where_at(CALLER), msg);
    vm.error_msg(&text)
}

/// "bad argument #i to 'f' (msg)" for the 0-based argument `i`, with the caller's position. `f` is
/// the function's qualified name, which its call site's name replaces; a method call does not count
/// `self`, as `luaL_argerror` has it.
pub fn arg_error(vm: &mut Vm, i: usize, f: &str, msg: &str) -> Value {
    let (name, method) = vm.native_name(f);
    match i + 1 - usize::from(method) {
        0 => lib_error(vm, &format!("calling '{name}' on bad self ({msg})")),
        n => lib_error(vm, &format!("bad argument #{n} to '{name}' ({msg})")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call_global(vm: &mut Vm, name: &str, args: &[Value]) -> Result<Vec<Value>, Value> {
        let f = vm.get_global(name);
        vm.call(f, args)
    }

    fn text(vm: &mut Vm, v: Value) -> String {
        String::from_utf8(vm.print_value(v)).unwrap()
    }

    #[test]
    fn tonumber_reads_lua_numerals() {
        let mut vm = Vm::new();
        open_all(&mut vm);
        let s = vm.string(b" 0x10 ");
        let r = call_global(&mut vm, "tonumber", &[s]).unwrap();
        assert_eq!(text(&mut vm, r[0]), "16");
        let s = vm.string(b"zz");
        let r = call_global(&mut vm, "tonumber", &[s, Value::int(36)]).unwrap();
        assert_eq!(text(&mut vm, r[0]), "1295");
    }

    #[test]
    fn select_counts_and_indexes() {
        let mut vm = Vm::new();
        open_all(&mut vm);
        let hash = vm.string(b"#");
        let r = call_global(&mut vm, "select", &[hash, Value::NIL, Value::NIL]).unwrap();
        assert_eq!(text(&mut vm, r[0]), "2");
        let r = call_global(&mut vm, "select", &[Value::int(-1), Value::int(1), Value::int(2)]).unwrap();
        assert_eq!(text(&mut vm, r[0]), "2");
    }

    #[test]
    fn pcall_reports_argument_errors() {
        let mut vm = Vm::new();
        open_all(&mut vm);
        let tbl = vm.get_global("table");
        let key = vm.string(b"insert");
        let insert = vm.get(tbl, key);
        let r = call_global(&mut vm, "pcall", &[insert, Value::NIL, Value::int(1)]).unwrap();
        assert_eq!(r[0], Value::FALSE);
        assert_eq!(text(&mut vm, r[1]), "bad argument #1 to 'table.insert' (table expected, got nil)");
    }
}
