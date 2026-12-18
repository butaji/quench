//! Conditional jumps: `if (R[a] op x) != c then go to the target`.

use super::{after, handler, reg};
use crate::value::{CANON_NAN, TAG_STR, Value};
use crate::vm::arith::{Order, raw_eq};
use crate::vm::code::I;
use crate::vm::run::dispatch;

/// Equality decided without metamethods or number conversion, when it can be.
#[inline(always)]
fn quick_eq(x: Value, y: Value) -> Option<bool> {
    if x.0 == y.0 {
        Some(x.0 != CANON_NAN)
    } else if Value::both_int(x, y) || x.is(TAG_STR) || y.is(TAG_STR) {
        Some(false)
    } else {
        None
    }
}

#[inline(always)]
fn quick_order(ord: Order, x: Value, y: Value) -> Option<bool> {
    let lt = ord == Order::Lt;
    if Value::both_int(x, y) {
        let (a, b) = (x.as_int(), y.as_int());
        Some(if lt { a < b } else { a <= b })
    } else if (x.is_float() || x.is_int()) && (y.is_float() || y.is_int()) {
        // An unboxed integer converts to a float exactly (48 bits).
        let f = |v: Value| if v.is_int() { v.as_int() as f64 } else { v.as_float() };
        let (a, b) = (f(x), f(y));
        Some(if lt { a < b } else { a <= b })
    } else {
        None
    }
}

/// The next cell of a conditional jump at `i` (falling through to `next`) whose condition is `cond`.
#[inline(always)]
fn branch(i: I, next: *const u64, cond: bool) -> *const u64 {
    if cond != (i.c() != 0) { i.target() } else { next }
}

/// Leaves the fast path for a cold handler deciding the jump by `$cond` (fallible; it may use only
/// the handler's arguments and `$i`).
macro_rules! decide {
    ($vm:ident, $pc:ident, $base:ident, $i:ident => $cond:expr) => {{
        #[cold]
        #[inline(never)]
        #[allow(unused_variables)]
        extern "rust-preserve-none" fn slow($vm: &mut crate::vm::Vm, $pc: *const u64, $base: *mut Value) -> crate::vm::run::Status {
            let $i = I($pc);
            $vm.save(after!($pc));
            match $cond {
                Ok(c) => dispatch!($vm, branch($i, after!($pc), c), $base),
                Err(()) => return crate::vm::run::Status::Error,
            }
        }
        become slow($vm, $pc, $base)
    }};
}

handler!(op_jeq, Jeq, |vm, pc, base, i| {
    match quick_eq(reg(base, i.a()), reg(base, i.b())) {
        Some(c) => dispatch!(vm, branch(i, after!(pc), c), base),
        None => decide!(vm, pc, base, i => vm.equal(reg(base, i.a()), reg(base, i.b()))),
    }
});

handler!(op_jeqk, JeqK, |vm, pc, base, i| {
    let (x, y) = (reg(base, i.a()), i.konst(OP));
    dispatch!(vm, branch(i, after!(pc), quick_eq(x, y).unwrap_or_else(|| raw_eq(x, y))), base)
});

handler!(op_jeqi, JeqI, |vm, pc, base, i| {
    let (x, y) = (reg(base, i.a()), Value::int(i.sb()));
    dispatch!(vm, branch(i, after!(pc), quick_eq(x, y).unwrap_or_else(|| raw_eq(x, y))), base)
});

/// An ordered jump: `$x op $y` with `ord`, operands as given.
macro_rules! ordered {
    ($name:ident, $opc:ident, $ord:expr, |$base:ident, $i:ident| ($x:expr, $y:expr)) => {
        handler!($name, $opc, |vm, pc, $base, $i| {
            match quick_order($ord, $x, $y) {
                Some(c) => dispatch!(vm, branch($i, after!(pc), c), $base),
                None => decide!(vm, pc, $base, $i => vm.order($ord, $x, $y)),
            }
        });
    };
}

ordered!(op_jlt, Jlt, Order::Lt, |base, i| (reg(base, i.a()), reg(base, i.b())));
ordered!(op_jle, Jle, Order::Le, |base, i| (reg(base, i.a()), reg(base, i.b())));
ordered!(op_jlti, JltI, Order::Lt, |base, i| (reg(base, i.a()), Value::int(i.sb())));
ordered!(op_jlei, JleI, Order::Le, |base, i| (reg(base, i.a()), Value::int(i.sb())));
ordered!(op_jgti, JgtI, Order::Lt, |base, i| (Value::int(i.sb()), reg(base, i.a())));
ordered!(op_jgei, JgeI, Order::Le, |base, i| (Value::int(i.sb()), reg(base, i.a())));
