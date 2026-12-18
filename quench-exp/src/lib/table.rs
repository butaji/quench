//! The table library (`ltablib.c`): insert, remove, concat, unpack and sort. Element access goes
//! through metamethods, as Lua 5.4's `lua_geti`/`lua_seti` do.

use super::args::{int_arg, check_table, opt_bytes, int_opt, LibResult};
use super::sort;
use super::{arg_error, geti, len_of, lib_error, seti, set_field, set_field_fn};
use crate::value::Value;
use crate::vm::{Args, NativeFn, Vm, type_name};

pub(crate) const FUNCTIONS: &[(&str, NativeFn)] = &[
    ("insert", insert),
    ("remove", remove),
    ("concat", concat),
    ("unpack", unpack),
    ("pack", pack),
    ("sort", sort::sort),
];

/// Most results `table.unpack` returns (`LUAI_MAXSTACK`: a stack holds no more).
const UNPACK_LIMIT: u64 = 1_000_000;

pub fn open(vm: &mut Vm) {
    let t = vm.table();
    for &(name, f) in FUNCTIONS {
        set_field_fn(vm, t, name, f);
    }
    vm.set_global("table", t);
}

/// `insert(t, v)` appends; `insert(t, pos, v)` shifts up from `pos`.
fn insert(vm: &mut Vm, a: Args) -> LibResult<usize> {
    let t = check_table(vm, a, 0, "table.insert")?;
    let end = len_of(vm, t)? + 1;
    match a.n {
        2 => {
            let v = vm.arg(a, 1);
            seti(vm, t, end, v)?;
        }
        3 => {
            let pos = int_arg(vm, a, 1, "table.insert")?;
            if (pos as u64).wrapping_sub(1) >= end as u64 {
                return Err(arg_error(vm, 1, "table.insert", "position out of bounds"));
            }
            for i in (pos + 1..=end).rev() {
                let prev = geti(vm, t, i - 1)?;
                seti(vm, t, i, prev)?;
            }
            let v = vm.arg(a, 2);
            seti(vm, t, pos, v)?;
        }
        _ => return Err(lib_error(vm, "wrong number of arguments to 'insert'")),
    }
    Ok(0)
}

/// `remove(t, pos)` shifts the elements above `pos` down and returns the removed one; `pos`
/// defaults to the length.
fn remove(vm: &mut Vm, a: Args) -> LibResult<usize> {
    let t = check_table(vm, a, 0, "table.remove")?;
    let size = len_of(vm, t)?;
    let mut pos = int_opt(vm, a, 1, "table.remove", size)?;
    if pos != size && (pos as u64).wrapping_sub(1) > size as u64 {
        return Err(arg_error(vm, 1, "table.remove", "position out of bounds"));
    }
    let removed = geti(vm, t, pos)?;
    while pos < size {
        let next = geti(vm, t, pos + 1)?;
        seti(vm, t, pos, next)?;
        pos += 1;
    }
    seti(vm, t, pos, Value::NIL)?;
    Ok(vm.ret(a, &[removed]))
}

/// `concat(t, sep, i, j)`: the elements i..j as strings joined by `sep`.
fn concat(vm: &mut Vm, a: Args) -> LibResult<usize> {
    let t = check_table(vm, a, 0, "table.concat")?;
    let sep = opt_bytes(vm, a, 1, "table.concat", b"")?;
    let first = int_opt(vm, a, 2, "table.concat", 1)?;
    let last = if vm.arg(a, 3).is_nil() { len_of(vm, t)? } else { int_arg(vm, a, 3, "table.concat")? };
    let mut buf = Vec::new();
    for i in first..=last {
        let v = geti(vm, t, i)?;
        push_element(vm, &mut buf, v, i)?;
        if i < last {
            buf.extend_from_slice(&sep);
        }
    }
    let s = vm.string(&buf);
    Ok(vm.ret(a, &[s]))
}

/// Appends a string or number element to `buf`; any other value is an error.
fn push_element(vm: &mut Vm, buf: &mut Vec<u8>, v: Value, i: i64) -> LibResult<()> {
    if let Some(s) = vm.str_bytes(v) {
        buf.extend_from_slice(s);
        return Ok(());
    }
    if Vm::number(v).is_some() {
        buf.extend(vm.print_value(v));
        return Ok(());
    }
    let msg = format!("invalid value ({}) at index {} in table for 'concat'", type_name(v), i);
    Err(lib_error(vm, &msg))
}

/// `pack(...)`: a table of the arguments, with their count in `n`.
fn pack(vm: &mut Vm, a: Args) -> LibResult<usize> {
    let t = vm.table();
    vm.registry.push(t);
    for i in 0..a.n {
        let v = vm.arg(a, i);
        seti(vm, t, i as i64 + 1, v)?;
    }
    let n = vm.int(a.n as i64);
    set_field(vm, t, "n", n);
    vm.registry.pop();
    Ok(vm.ret(a, &[t]))
}

/// `unpack(t, i, j)`: the elements i..j of `t`, `i` defaulting to 1 and `j` to the length.
fn unpack(vm: &mut Vm, a: Args) -> LibResult<usize> {
    let t = vm.arg(a, 0);
    let first = int_opt(vm, a, 1, "table.unpack", 1)?;
    let last = if vm.arg(a, 2).is_nil() { len_of(vm, t)? } else { int_arg(vm, a, 2, "table.unpack")? };
    if first > last {
        return Ok(0);
    }
    if (last as u64).wrapping_sub(first as u64) >= UNPACK_LIMIT {
        return Err(lib_error(vm, "too many results to unpack"));
    }
    let mut vals = Vec::with_capacity((last - first + 1) as usize);
    for i in first..=last {
        vals.push(geti(vm, t, i)?);
    }
    Ok(vm.ret(a, &vals))
}
