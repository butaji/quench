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

/// The bitmap of the bytes of `set`: bit `b` is set when `b` is in it.
fn byte_set(set: &[u8]) -> [u64; 4] {
    let mut m = [0u64; 4];
    for &b in set {
        m[usize::from(b >> 6)] |= 1 << (b & 63);
    }
    m
}

thread_local! {
    /// The bitmaps of the sets scanned lately, by their bytes: a scanner passes the same few sets
    /// (its byte classes) again and again.
    static SETS: std::cell::RefCell<Vec<(Vec<u8>, [u64; 4])>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Calls `f` with the bitmap of `set`, built once while it stays among the recent sets.
fn with_set<R>(set: &[u8], f: impl FnOnce(&[u64; 4]) -> R) -> R {
    const RECENT: usize = 8;
    SETS.with(|sets| {
        let mut sets = sets.borrow_mut();
        let i = match sets.iter().position(|(s, _)| s == set) {
            Some(i) => i,
            None => {
                if sets.len() == RECENT {
                    sets.remove(0);
                }
                sets.push((set.to_vec(), byte_set(set)));
                sets.len() - 1
            }
        };
        f(&sets[i].1)
    })
}

/// The first position from `i` (1-based) whose byte is in `set` when `keep` is false, else the first
/// whose byte is not in it; the string's end + 1 when there is none.
fn scan(vm: &mut Vm, a: &[Value], keep: bool) -> Res {
    let i = int(vm, a, 1).max(1) as usize;
    let s = bytes(vm, a, 0);
    let p = with_set(bytes(vm, a, 2), |set| {
        let mut p = i;
        while p <= s.len() && (set[usize::from(s[p - 1] >> 6)] >> (s[p - 1] & 63) & 1 == 1) == keep {
            p += 1;
        }
        p
    });
    Ok(Value::int(p as i64))
}

/// `(str-span s i set)`: the end of the run of bytes from `i` that are in `set` (1-based).
pub fn span(vm: &mut Vm, a: &[Value]) -> Res {
    scan(vm, a, true)
}

/// `(str-cspan s i set)`: the end of the run of bytes from `i` that are not in `set` (1-based).
pub fn cspan(vm: &mut Vm, a: &[Value]) -> Res {
    scan(vm, a, false)
}
