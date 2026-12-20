//! Primitives of the base library: conversion, raw access, metatables, iteration and output.

use super::{Res, arg, int};
use crate::qc::rt::Results;
use crate::value::Value;
use crate::vm::{N, Vm};

/// `(to-string v)`: `tostring(v)`, with `__tostring` and `__name`.
pub fn to_string(vm: &mut Vm, a: &[Value]) -> Res {
    vm.tostring(arg(a, 0))
}

/// `(to-number v)`: the number a numeric string or number denotes, or nil.
pub fn to_number(vm: &mut Vm, a: &[Value]) -> Res {
    Ok(match Vm::to_number(arg(a, 0)) {
        Some(N::I(i)) => vm.int(i),
        Some(N::F(f)) => Value::float(f),
        None => Value::NIL,
    })
}

/// `(parse-radix s base)`: the integer `s` spells in `base`, or nil.
pub fn parse_radix(vm: &mut Vm, a: &[Value]) -> Res {
    let base = int(vm, a, 1) as u32;
    let parsed = vm.str_bytes(arg(a, 0)).and_then(|s| crate::num::parse_radix(s, base));
    Ok(parsed.map_or(Value::NIL, |n| vm.int(n)))
}

/// `(where level)`: the position prefix of the Lua function `level` levels up.
pub fn where_at(vm: &mut Vm, a: &[Value]) -> Res {
    let level = int(vm, a, 0) as usize;
    let prefix = vm.where_at(level);
    Ok(vm.string(prefix.as_bytes()))
}

/// `(write s)`: `s` to the buffered standard output.
pub fn write(vm: &mut Vm, a: &[Value]) -> Res {
    let s = arg(a, 0);
    // SAFETY: the string is live and the output buffer is not part of it.
    let bytes = unsafe { &*std::ptr::from_ref(vm.str_bytes(s).unwrap_or(&[])) };
    vm.write(bytes);
    Ok(Value::NIL)
}

pub fn raw_equal(_vm: &mut Vm, a: &[Value]) -> Res {
    Ok(Value::bool(Vm::raw_equal(arg(a, 0), arg(a, 1))))
}

/// `(raw-len v)`: the length of a table or string without metamethods, or nil.
pub fn raw_len(vm: &mut Vm, a: &[Value]) -> Res {
    Ok(vm.raw_len(arg(a, 0)).map_or(Value::NIL, |n| vm.int(n as i64)))
}

pub fn raw_get(vm: &mut Vm, a: &[Value]) -> Res {
    Ok(vm.get(arg(a, 0), arg(a, 1)))
}

/// `(raw-set t k v)`: `t[k] = v` without metamethods; returns `t`.
pub fn raw_set(vm: &mut Vm, a: &[Value]) -> Res {
    vm.set(arg(a, 0), arg(a, 1), arg(a, 2))?;
    Ok(arg(a, 0))
}

/// `(heap-set t k v)`: `t[k] = v` through `__newindex` (lua_seti), the guest heap's one write. Its
/// kind `write` (qc/lib/prims.qc) makes it the only effect a library function performs; it returns nil.
pub fn heap_set(vm: &mut Vm, a: &[Value]) -> Res {
    vm.newindex_value(arg(a, 0), arg(a, 1), arg(a, 2))?;
    Ok(Value::NIL)
}

pub fn get_metatable(vm: &mut Vm, a: &[Value]) -> Res {
    Ok(vm.get_metatable(arg(a, 0)))
}

#[inline]
pub fn set_metatable(vm: &mut Vm, a: &[Value]) -> Res {
    vm.set_metatable(arg(a, 0), arg(a, 1));
    Ok(arg(a, 0))
}

/// `(metafield v key)`: the field `key` (a string) of `v`'s metatable, or nil.
#[inline]
pub fn metafield(vm: &mut Vm, a: &[Value]) -> Res {
    let mt = vm.get_metatable(arg(a, 0));
    Ok(if mt.is_nil() { Value::NIL } else { vm.get(mt, arg(a, 1)) })
}

/// `(next* t k)`: the key after `k` and its value (all values: the pair, or nil at the end).
pub fn next(vm: &mut Vm, a: &[Value], r: &Results) -> Res {
    Ok(match vm.next(arg(a, 0), arg(a, 1))? {
        Some((key, v)) => crate::qc::rt::set(r, &[key, v]),
        None => crate::qc::rt::set(r, &[Value::NIL]),
    })
}

/// `(lib-len t)`: `#t` through `__len`, an integer (`luaL_len`).
pub fn lib_len(vm: &mut Vm, a: &[Value]) -> Res {
    let n = crate::lib::len_of(vm, arg(a, 0))?;
    Ok(vm.int(n))
}

/// `(spread* t n)`: the items `t[1..n]` as all the values (none when `n` is 0).
pub fn spread(vm: &mut Vm, a: &[Value], r: &Results) -> Res {
    let n = int(vm, a, 1);
    let items: Vec<Value> = (1..=n).map(|i| vm.get(arg(a, 0), Value::int(i))).collect();
    Ok(crate::qc::rt::set(r, &items))
}

/// `(tree-node tag line kids)`: the tree node `{tag, line, kid...}` of the table `kids`' values,
/// its table sized once (a parser's node; the kids hold no nil).
pub fn tree_node(vm: &mut Vm, a: &[Value]) -> Res {
    let kids = arg(a, 2);
    let n = vm.raw_len(kids).unwrap_or(0);
    let node = vm.table_with(n + 2, 0);
    vm.set(node, Value::int(1), arg(a, 0))?;
    vm.set(node, Value::int(2), arg(a, 1))?;
    for i in 1..=n {
        let kid = vm.get(kids, Value::int(i as i64));
        vm.set(node, Value::int(i as i64 + 2), kid)?;
    }
    Ok(node)
}
