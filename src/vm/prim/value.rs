//! Value prims: arithmetic, comparison, truth, and the control choices a Block ends in.

use crate::value::{NAN_WORD, SIGN_BIT, TAG_STR, TAG_TABLE, Value};
use crate::vm::arith::{Arith, Order, float_arith};

/// A value as it is (a register or constant moved).
#[inline(always)]
pub(crate) fn id(v: Value) -> Value {
    v
}

/// An option as it is: the guard over a value that is already an option.
#[inline(always)]
pub(crate) fn some<T>(o: Option<T>) -> Option<T> {
    o
}

/// Whether two values are one: equality for values equal only to themselves.
#[inline(always)]
pub(crate) fn same(x: Value, y: Value) -> bool {
    x.0 == y.0
}

/// The boolean of a flag field (nonzero: true).
#[inline(always)]
pub(crate) fn boolean(flag: usize) -> Value {
    Value::bool(flag != 0)
}

#[inline(always)]
pub(crate) fn not(v: Value) -> Value {
    Value::bool(!v.truthy())
}

/// Whether a test's outcome differs from the cell's flag (a conditional jump is taken).
#[inline(always)]
pub(crate) fn differs(cond: bool, flag: usize) -> bool {
    cond != (flag != 0)
}

#[inline(always)]
pub(crate) fn pick(cond: bool, then: *const u64, other: *const u64) -> *const u64 {
    if cond { then } else { other }
}

#[inline(always)]
pub(crate) fn non_nil(v: Value) -> Option<Value> {
    (!v.is_nil()).then_some(v)
}

#[inline(always)]
pub(crate) fn js_truthy(v: Value, js_null: Value) -> bool {
    if v.is_nil() || v.0 == Value::FALSE.0 || v.0 == js_null.0 {
        return false;
    }
    if v.is_int() {
        return v.as_int() != 0;
    }
    if v.is_float() {
        let f = v.as_float();
        return f != 0.0 && !f.is_nan();
    }
    if v.is(TAG_STR) {
        // SAFETY: `v` is a live string.
        return unsafe { (*v.as_ptr::<crate::heap::str::Str>()).len != 0 };
    }
    true
}

#[inline(always)]
pub(crate) fn js_new_ret(obj: Value, rv: Value) -> Value {
    if rv.is(TAG_TABLE) || rv.is(crate::value::TAG_FUNC) { rv } else { obj }
}

/// `x op y` when both are unboxed integers giving an unboxed integer, or both floats.
#[inline(always)]
pub(crate) fn arith(op: Arith, x: Value, y: Value) -> Option<Value> {
    use Arith::*;
    if Value::both_int(x, y) {
        let (a, b) = (x.as_int(), y.as_int());
        let r = match op {
            Add | Sub => return Value::add_ints(x, y, op == Sub),
            Mul => a.checked_mul(b)?,
            Mod if b != 0 => {
                let r = a % b;
                if r != 0 && (r ^ b) < 0 { r + b } else { r }
            }
            IDiv if b != 0 => {
                let q = a / b;
                if a % b != 0 && (a ^ b) < 0 { q - 1 } else { q }
            }
            BAnd => a & b,
            BOr => a | b,
            BXor => a ^ b,
            Div => return Some(Value::computed(a as f64 / b as f64)),
            // Unboxed integers are 48-bit: negation cannot overflow i64; int_fits rejects -INT_MIN.
            Unm => -a,
            BNot => !a,
            _ => return None,
        };
        return Value::int_fits(r).then(|| Value::int(r));
    }
    // Float `%` and `^` call libm (no SSE4.1 `floor` in the baseline target): they stay off the
    // frameless fast path.
    if x.is_float() && y.is_float() {
        let (a, b) = (x.as_float(), y.as_float());
        return match op {
            Add | Sub | Mul | Div | Unm => Some(Value::computed(float_arith(op, a, b))),
            IDiv => floor_quotient(a / b).map(Value::computed),
            _ => None,
        };
    }
    None
}

/// The floor of a float quotient, bit for bit what `(a / b).floor()` gives, for a quotient below
/// 2^52 in magnitude; nan, inf and the larger quotients (None) take the runtime. Truncation, then
/// one step down for a negative fraction; a zero keeps the quotient's sign.
#[inline(always)]
pub(crate) fn floor_quotient(q: f64) -> Option<f64> {
    if q.is_nan() || q.abs() >= 4503599627370496.0 {
        return None;
    }
    let t = q as i64;
    let n = t - i64::from((t as f64) > q);
    Some(if n == 0 { q * 0.0 } else { n as f64 })
}

/// `x op k` for a float constant `k` and a number `x` (an unboxed integer converts exactly).
#[inline(always)]
pub(crate) fn arith_float(op: Arith, x: Value, k: Value) -> Option<Value> {
    let a = if x.is_float() {
        x.as_float()
    } else if x.is_int() {
        x.as_int() as f64
    } else {
        return None;
    };
    Some(Value::computed(float_arith(op, a, k.as_float())))
}

/// Equality decided without metamethods or number conversion, when it can be: unequal words are
/// unequal values but for two numbers or two tables.
#[inline(always)]
pub(crate) fn eq(x: Value, y: Value) -> Option<bool> {
    if x.0 == y.0 {
        Some(x.0 | SIGN_BIT != NAN_WORD)
    } else if Value::both_int(x, y) || x.is(TAG_STR) || y.is(TAG_STR) || x.is(TAG_TABLE) != y.is(TAG_TABLE) {
        Some(false)
    } else {
        None
    }
}

#[inline(always)]
pub(crate) fn order(ord: Order, x: Value, y: Value) -> Option<bool> {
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

