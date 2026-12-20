//! String primitives: bytes in, bytes out. Positions are 1-based and already clamped to the
//! string by the library.

use super::{Res, arg, int};
use crate::value::Value;
use crate::vm::Vm;

fn bytes<'v>(vm: &'v Vm, a: &[Value], i: usize) -> &'v [u8] {
    vm.str_bytes(arg(a, i)).unwrap_or(&[])
}

/// `(to-str v)`: a string as it is, a number as its text (`luaL_checklstring`), else nil.
pub fn to_str(vm: &mut Vm, a: &[Value]) -> Res {
    let v = arg(a, 0);
    if vm.str_bytes(v).is_some() {
        return Ok(v);
    }
    if Vm::number(v).is_none() {
        return Ok(Value::NIL);
    }
    let text = vm.print_value(v);
    Ok(vm.string(&text))
}

#[inline]
pub fn len(vm: &mut Vm, a: &[Value]) -> Res {
    Ok(Value::int(bytes(vm, a, 0).len() as i64))
}

/// Pieces up to this many bytes are edited and interned in a stack buffer, with no heap copy.
const STACK_PIECE: usize = 64;

/// Interns the bytes `s[r]`, edited in place by `edit` first. The copy lives on the stack for
/// short pieces; the one helper for every string primitive that derives a new string.
fn intern_piece(vm: &mut Vm, s: Value, r: std::ops::Range<usize>, edit: impl FnOnce(&mut [u8])) -> Value {
    let src = vm.str_bytes(s).unwrap_or(&[]);
    if r.len() <= STACK_PIECE {
        let mut buf = [0u8; STACK_PIECE];
        let piece = &mut buf[..r.len()];
        piece.copy_from_slice(&src[r]);
        edit(piece);
        vm.string(piece)
    } else {
        let mut piece = src[r].to_vec();
        edit(&mut piece);
        vm.string(&piece)
    }
}

/// `(str-sub s i j)`: bytes `i..=j` (empty when `i > j`).
#[inline]
pub fn sub(vm: &mut Vm, a: &[Value]) -> Res {
    let (i, j) = (int(vm, a, 1), int(vm, a, 2));
    let r = if i <= j { i as usize - 1..j as usize } else { 0..0 };
    Ok(intern_piece(vm, arg(a, 0), r, |_| {}))
}

/// `(str-byte s i)`: the byte at `i`.
pub fn byte(vm: &mut Vm, a: &[Value]) -> Res {
    let i = int(vm, a, 1);
    Ok(Value::int(i64::from(bytes(vm, a, 0)[i as usize - 1])))
}

/// `(str-char c)`: the one-byte string of `c`.
pub fn char(vm: &mut Vm, a: &[Value]) -> Res {
    let c = int(vm, a, 0) as u8;
    Ok(vm.string(&[c]))
}

/// `(str-prefix? s p)`.
pub fn has_prefix(vm: &mut Vm, a: &[Value]) -> Res {
    Ok(Value::bool(bytes(vm, a, 0).starts_with(bytes(vm, a, 1))))
}

pub fn lower(vm: &mut Vm, a: &[Value]) -> Res {
    let n = bytes(vm, a, 0).len();
    Ok(intern_piece(vm, arg(a, 0), 0..n, |s| s.make_ascii_lowercase()))
}

pub fn upper(vm: &mut Vm, a: &[Value]) -> Res {
    let n = bytes(vm, a, 0).len();
    Ok(intern_piece(vm, arg(a, 0), 0..n, |s| s.make_ascii_uppercase()))
}

pub fn reverse(vm: &mut Vm, a: &[Value]) -> Res {
    let n = bytes(vm, a, 0).len();
    Ok(intern_piece(vm, arg(a, 0), 0..n, |s| s.reverse()))
}

/// `(str-rep s n sep)`: `s` `n` times with `sep` between, or nil when the result is too large.
pub fn rep(vm: &mut Vm, a: &[Value]) -> Res {
    let n = int(vm, a, 1);
    let (s, sep) = (bytes(vm, a, 0), bytes(vm, a, 2));
    if n <= 0 {
        return Ok(vm.string(b""));
    }
    let count = n as usize;
    let size = s.len().checked_mul(count).and_then(|b| b.checked_add(sep.len().checked_mul(count - 1)?));
    let Some(size) = size.filter(|&b| b < isize::MAX as usize) else { return Ok(Value::NIL) };
    let mut out = Vec::with_capacity(size);
    for k in 0..count {
        if k > 0 {
            out.extend_from_slice(sep);
        }
        out.extend_from_slice(s);
    }
    Ok(vm.string(&out))
}

/// `(join parts sep n)`: the strings `parts[1..n]` (already checked) joined by `sep`.
pub fn join(vm: &mut Vm, a: &[Value]) -> Res {
    let n = int(vm, a, 2);
    let mut buf = Vec::new();
    for i in 1..=n {
        let piece = vm.get(arg(a, 0), Value::int(i));
        buf.extend_from_slice(vm.str_bytes(piece).unwrap_or(&[]));
        if i < n {
            buf.extend_from_slice(bytes(vm, a, 1));
        }
    }
    Ok(vm.string(&buf))
}
