//! Conditional jumps: `if (R[a] op x) != c then pc += d`.

use super::{handler, jump, konst, reg};
use crate::op::Ins;
use crate::value::{CANON_NAN, TAG_STR, Value};
use crate::vm::Vm;
use crate::vm::arith::{Order, raw_eq};
use crate::vm::run::{Status, dispatch};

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

/// The next instruction of a conditional jump whose condition is `cond`.
#[inline(always)]
fn branch(pc: *const Ins, i: Ins, cond: bool) -> *const Ins {
    if cond != (i.c() != 0) { jump(pc, i) } else { super::after(pc) }
}

/// Leaves the fast path for a cold handler deciding the jump by `$cond` (fallible; it may use only
/// the handler's arguments and `$i`).
macro_rules! decide {
    ($vm:ident, $pc:ident, $base:ident, $k:ident, $i:ident => $cond:expr) => {{
        #[cold]
        #[inline(never)]
        #[allow(unused_variables)]
        extern "rust-preserve-none" fn slow($vm: &mut Vm, $pc: *const Ins, $base: *mut Value, $k: *const Value) -> Status {
            // SAFETY: the instruction of the handler that left its fast path.
            let $i = unsafe { *$pc };
            $vm.save($pc);
            match $cond {
                Ok(c) => dispatch!($vm, branch($pc, $i, c), $base, $k),
                Err(()) => return Status::Error,
            }
        }
        become slow($vm, $pc, $base, $k)
    }};
}

handler!(op_jeq, |vm, pc, base, k, i| {
    let (x, y) = (reg(base, i.a()), reg(base, i.b()));
    match quick_eq(x, y) {
        Some(c) => dispatch!(vm, branch(pc, i, c), base, k),
        None => decide!(vm, pc, base, k, i => vm.equal(reg(base, i.a()), reg(base, i.b()))),
    }
});

handler!(op_jeqk, |vm, pc, base, k, i| {
    let (x, y) = (reg(base, i.a()), konst(k, i.b()));
    dispatch!(vm, branch(pc, i, quick_eq(x, y).unwrap_or_else(|| raw_eq(x, y))), base, k)
});

handler!(op_jeqi, |vm, pc, base, k, i| {
    let (x, y) = (reg(base, i.a()), Value::int(i.sb()));
    dispatch!(vm, branch(pc, i, quick_eq(x, y).unwrap_or_else(|| raw_eq(x, y))), base, k)
});

/// An ordered jump: `$x op $y` with `ord`, operands as given.
macro_rules! ordered {
    ($name:ident, $ord:expr, |$base:ident, $i:ident| ($x:expr, $y:expr)) => {
        handler!($name, |vm, pc, $base, k, $i| {
            let (x, y) = ($x, $y);
            match quick_order($ord, x, y) {
                Some(c) => dispatch!(vm, branch(pc, $i, c), $base, k),
                None => decide!(vm, pc, $base, k, $i => vm.order($ord, $x, $y)),
            }
        });
    };
}

ordered!(op_jlt, Order::Lt, |base, i| (reg(base, i.a()), reg(base, i.b())));
ordered!(op_jle, Order::Le, |base, i| (reg(base, i.a()), reg(base, i.b())));
ordered!(op_jlti, Order::Lt, |base, i| (reg(base, i.a()), Value::int(i.sb())));
ordered!(op_jlei, Order::Le, |base, i| (reg(base, i.a()), Value::int(i.sb())));
ordered!(op_jgti, Order::Lt, |base, i| (Value::int(i.sb()), reg(base, i.a())));
ordered!(op_jgei, Order::Le, |base, i| (Value::int(i.sb()), reg(base, i.a())));
