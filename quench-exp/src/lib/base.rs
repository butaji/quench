//! The base library (`lbaselib.c`): printing and conversion, metatables, raw access, iteration,
//! and the protected call and error functions.

use super::args::{check_any, check_function, int_arg, check_table, int_opt, type_error};
use super::{arg_error, geti, lib_error, CALLER};
use crate::num;
use crate::value::{Value, TAG_STR, TAG_TABLE};
use crate::vm::{Args, N, NativeFn, Vm, type_name};
use std::ops::RangeInclusive;

const FUNCTIONS: &[(&str, NativeFn)] = &[
    ("print", print),
    ("tostring", tostring),
    ("tonumber", tonumber),
    ("type", type_of),
    ("ipairs", ipairs),
    ("pairs", pairs),
    ("next", next),
    ("select", select),
    ("setmetatable", setmetatable),
    ("getmetatable", getmetatable),
    ("rawget", rawget),
    ("rawset", rawset),
    ("rawequal", rawequal),
    ("rawlen", rawlen),
    ("assert", assert),
    ("error", error),
    ("pcall", pcall),
    ("xpcall", xpcall),
];

/// `tonumber(s, base)` accepts bases in this range.
const BASE_RANGE: RangeInclusive<i64> = 2..=36;
/// `pairs` returns the iterator, the state and the control value.
const ITERATOR_TRIPLE: usize = 3;

pub fn open(vm: &mut Vm) {
    for &(name, f) in FUNCTIONS {
        vm.register_native(name, f);
    }
    let version = vm.string(b"Lua 5.4");
    vm.set_global("_VERSION", version);
}

fn print(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let mut out = Vec::new();
    for i in 0..a.n {
        if i > 0 {
            out.push(b'\t');
        }
        let v = vm.arg(a, i);
        let text = vm.tostring(v)?;
        out.extend_from_slice(vm.str_bytes(text).unwrap_or(&[]));
    }
    out.push(b'\n');
    vm.write(&out);
    Ok(0)
}

fn tostring(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let v = check_any(vm, a, 0, "tostring")?;
    let s = vm.tostring(v)?;
    Ok(vm.ret(a, &[s]))
}

fn type_of(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let v = check_any(vm, a, 0, "type")?;
    let name = vm.string(type_name(v).as_bytes());
    Ok(vm.ret(a, &[name]))
}

/// `tonumber(v)` converts a number or numeric string; with a base, digits of that base.
fn tonumber(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let v = check_any(vm, a, 0, "tonumber")?;
    if a.n < 2 || vm.arg(a, 1).is_nil() {
        let r = Vm::to_number(v).map_or(Value::NIL, |n| number_value(vm, n));
        return Ok(vm.ret(a, &[r]));
    }
    let base = int_arg(vm, a, 1, "tonumber")?;
    let text = match vm.str_bytes(v) {
        Some(s) => s.to_vec(),
        None => return Err(type_error(vm, a, 0, "tonumber", "string")),
    };
    if !BASE_RANGE.contains(&base) {
        return Err(arg_error(vm, 1, "tonumber", "base out of range"));
    }
    let r = match num::parse_radix(&text, base as u32) {
        Some(n) => vm.int(n),
        None => Value::NIL,
    };
    Ok(vm.ret(a, &[r]))
}

fn number_value(vm: &mut Vm, n: N) -> Value {
    match n {
        N::I(i) => vm.int(i),
        N::F(f) => Value::float(f),
    }
}

fn ipairs(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let t = check_any(vm, a, 0, "ipairs")?;
    let iter = vm.native(ipairs_step);
    Ok(vm.ret(a, &[iter, t, Value::int(0)]))
}

fn ipairs_step(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let t = vm.arg(a, 0);
    let i = int_arg(vm, a, 1, "ipairs")?.wrapping_add(1);
    let v = geti(vm, t, i)?;
    if v.is_nil() {
        return Ok(vm.ret(a, &[Value::NIL]));
    }
    let k = vm.int(i);
    Ok(vm.ret(a, &[k, v]))
}

fn pairs(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let t = check_any(vm, a, 0, "pairs")?;
    let hook = vm.metafield(t, "__pairs");
    if !hook.is_nil() {
        let mut r = vm.call(hook, &[t])?;
        r.resize(ITERATOR_TRIPLE, Value::NIL);
        return Ok(vm.ret(a, &r));
    }
    let iter = vm.native(next);
    Ok(vm.ret(a, &[iter, t, Value::NIL]))
}

fn next(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let t = check_table(vm, a, 0, "next")?;
    let k = vm.arg(a, 1);
    match vm.next(t, k)? {
        Some((key, v)) => Ok(vm.ret(a, &[key, v])),
        None => Ok(vm.ret(a, &[Value::NIL])),
    }
}

/// `select('#', ...)` counts the varargs; `select(n, ...)` returns from the n-th, negative n
/// counting from the end.
fn select(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let is_count = vm.str_bytes(vm.arg(a, 0)).is_some_and(|s| s.first() == Some(&b'#'));
    if is_count {
        let count = vm.int(a.n as i64 - 1);
        return Ok(vm.ret(a, &[count]));
    }
    let sel = int_arg(vm, a, 0, "select")?;
    let n = a.n as i64;
    let from = if sel < 0 { n + sel } else { sel.min(n) };
    if from < 1 {
        return Err(arg_error(vm, 0, "select", "index out of range"));
    }
    let rest: Vec<Value> = (from as usize..a.n).map(|i| vm.arg(a, i)).collect();
    Ok(vm.ret(a, &rest))
}

fn setmetatable(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let t = check_table(vm, a, 0, "setmetatable")?;
    let mt = vm.arg(a, 1);
    if a.n < 2 || !(mt.is_nil() || mt.is(TAG_TABLE)) {
        return Err(type_error(vm, a, 1, "setmetatable", "nil or table"));
    }
    if !vm.metafield(t, "__metatable").is_nil() {
        return Err(lib_error(vm, "cannot change a protected metatable"));
    }
    vm.set_metatable(t, mt);
    Ok(vm.ret(a, &[t]))
}

fn getmetatable(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let v = check_any(vm, a, 0, "getmetatable")?;
    let mt = vm.get_metatable(v);
    if mt.is_nil() {
        return Ok(vm.ret(a, &[Value::NIL]));
    }
    let protected = vm.metafield(v, "__metatable");
    let r = if protected.is_nil() { mt } else { protected };
    Ok(vm.ret(a, &[r]))
}

fn rawget(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let t = check_table(vm, a, 0, "rawget")?;
    let k = check_any(vm, a, 1, "rawget")?;
    let v = vm.get(t, k);
    Ok(vm.ret(a, &[v]))
}

fn rawset(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let t = check_table(vm, a, 0, "rawset")?;
    let k = check_any(vm, a, 1, "rawset")?;
    let v = check_any(vm, a, 2, "rawset")?;
    vm.set(t, k, v)?;
    Ok(vm.ret(a, &[t]))
}

fn rawequal(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let x = check_any(vm, a, 0, "rawequal")?;
    let y = check_any(vm, a, 1, "rawequal")?;
    let eq = Value::bool(Vm::raw_equal(x, y));
    Ok(vm.ret(a, &[eq]))
}

fn rawlen(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let v = vm.arg(a, 0);
    let Some(n) = vm.raw_len(v) else {
        return Err(type_error(vm, a, 0, "rawlen", "table or string"));
    };
    let r = vm.int(n as i64);
    Ok(vm.ret(a, &[r]))
}

/// `assert(v, msg)`: returns its arguments when `v` is truthy; otherwise raises `msg` (default
/// "assertion failed!") with the position of the caller, as `error` does at level 1.
fn assert(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let v = check_any(vm, a, 0, "assert")?;
    if v.truthy() {
        let all: Vec<Value> = (0..a.n).map(|i| vm.arg(a, i)).collect();
        return Ok(vm.ret(a, &all));
    }
    let msg = if a.n >= 2 { vm.arg(a, 1) } else { vm.string(b"assertion failed!") };
    Err(with_position(vm, msg, CALLER))
}

/// `error(msg, level)`: raises `msg`, prefixed with the position of `level` when it is a string.
fn error(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let msg = vm.arg(a, 0);
    let level = int_opt(vm, a, 1, "error", CALLER as i64)?;
    let level = usize::try_from(level).unwrap_or(0);
    Err(with_position(vm, msg, level))
}

/// A string message with the position of `level` prefixed; other values unchanged.
fn with_position(vm: &mut Vm, msg: Value, level: usize) -> Value {
    if level == 0 || !msg.is(TAG_STR) {
        return msg;
    }
    let mut bytes = vm.where_at(level).into_bytes();
    bytes.extend_from_slice(vm.str_bytes(msg).unwrap_or(&[]));
    vm.string(&bytes)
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

/// `pcall(f, ...)`: `true` and f's results, or `false` and the error value.
fn pcall(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let f = check_any(vm, a, 0, "pcall")?;
    let rest: Vec<Value> = (1..a.n).map(|i| vm.arg(a, i)).collect();
    let out = match vm.call(f, &rest) {
        Ok(vals) => std::iter::once(Value::TRUE).chain(vals).collect(),
        Err(e) => vec![Value::FALSE, e],
    };
    Ok(vm.ret(a, &out))
}
