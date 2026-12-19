//! Numeric-for prims. A loop over integers precomputes its iteration count (Lua 5.4's scheme): R[a]
//! is the internal index, R[a+1] the remaining count, R[a+2] the step, R[a+3] the control variable.
//! When every index fits unboxed, the count is a raw word below 2^48 (a float bit pattern, so the
//! collector skips it) and the step an unboxed integer; otherwise the count and step are boxed
//! integers, which sends each step to the slow path.

use crate::heap::func::BigInt;
use crate::value::Value;
use crate::vm::Vm;
use crate::num::TWO_63;
use crate::vm::arith::{N, float_to_int, number};

use super::{reg, set};

/// A step of an unboxed integer loop with count left: the count down, the index and control
/// variable up by the step.
#[inline(always)]
pub(crate) fn for_int(base: *mut Value, a: usize) {
    let (count, step) = (reg(base, a + 1).0, reg(base, a + 2));
    set(base, a + 1, Value(count - 1));
    let v = Value::int(reg(base, a).as_int() + step.as_int());
    set(base, a, v);
    set(base, a + 3, v);
}

/// Whether the numeric for at R[a] is an integer loop that runs at least once with an unboxed
/// integer index, limit and nonzero step: the case `for_int_prep` prepares inline.
#[inline(always)]
pub(crate) fn for_fast(base: *mut Value, a: usize) -> bool {
    let (i, l, s) = (reg(base, a), reg(base, a + 1), reg(base, a + 2));
    if !(i.is_int() && l.is_int() && s.is_int()) {
        return false;
    }
    let (i, l, s) = (i.as_int(), l.as_int(), s.as_int());
    s != 0 && if s > 0 { i <= l } else { i >= l }
}

/// Prepares an integer loop `for_fast` accepted: the count of steps after the first (the
/// unsigned quotient of the distance by the step's magnitude, below 2^48: a raw word), and the
/// control variable (a copy of the index, which already is a boxed integer).
#[inline(always)]
pub(crate) fn for_int_prep(base: *mut Value, a: usize) {
    let (i, l, s) = (reg(base, a).as_int(), reg(base, a + 1).as_int(), reg(base, a + 2).as_int());
    let count = if s > 0 { (l - i) as u64 / s as u64 } else { (i - l) as u64 / (-s) as u64 };
    set(base, a + 1, Value(count));
    set(base, a + 3, reg(base, a));
}

/// Whether a raw count word is nonzero.
#[inline(always)]
pub(crate) fn nonzero(count: Value) -> bool {
    count.0 != 0
}

/// The integer limit of a loop with integer step `s`; None: the loop runs zero times.
fn int_limit(lim: N, s: i64) -> Option<i64> {
    match lim {
        N::I(l) => Some(l),
        N::F(f) if f.is_nan() => None,
        N::F(f) => {
            let r = if s < 0 { f.ceil() } else { f.floor() };
            match float_to_int(r) {
                Some(l) => Some(l),
                None if r >= TWO_63 => (s > 0).then_some(i64::MAX),
                None => (s < 0).then_some(i64::MIN),
            }
        }
    }
}

impl Vm {
    fn for_error(&mut self, what: &str) -> Result<bool, ()> {
        self.err = self.error_at(&format!("'for' {what}"));
        Err(())
    }

    /// Lua's `luaG_forerror`: loop control value `v` (`what`) is not a number.
    fn for_type_error(&mut self, what: &str, v: Value) -> Result<bool, ()> {
        self.err = self.error_at(&format!("bad 'for' {what} (number expected, got {})", self.type_of(v)));
        Err(())
    }

    /// Prepares the loop at R[a]; Ok(whether it runs).
    #[cold]
    pub(crate) fn for_prep(&mut self, base: *mut Value, a: usize) -> Result<bool, ()> {
        let (init, limit, step) = (number(reg(base, a)), number(reg(base, a + 1)), number(reg(base, a + 2)));
        let Some(limit) = limit else { return self.for_type_error("limit", reg(base, a + 1)) };
        match (init, step) {
            (Some(N::I(i)), Some(N::I(s))) => self.int_prep(base, a, i, limit, s),
            (Some(i), Some(s)) => {
                let (i, l, s) = (i.float(), limit.float(), s.float());
                if s == 0.0 {
                    return self.for_error("step is zero");
                }
                for (r, v) in [(a, i), (a + 1, l), (a + 2, s), (a + 3, i)] {
                    set(base, r, Value::float(v));
                }
                Ok(if s > 0.0 { i <= l } else { i >= l })
            }
            (None, _) => self.for_type_error("initial value", reg(base, a)),
            (_, None) => self.for_type_error("step", reg(base, a + 2)),
        }
    }

    fn int_prep(&mut self, base: *mut Value, a: usize, i: i64, limit: N, s: i64) -> Result<bool, ()> {
        if s == 0 {
            return self.for_error("step is zero");
        }
        let Some(l) = int_limit(limit, s) else { return Ok(false) };
        if if s > 0 { i > l } else { i < l } {
            return Ok(false);
        }
        let count = if s > 0 { (l as u64).wrapping_sub(i as u64) / s as u64 } else { (i as u64).wrapping_sub(l as u64) / ((-(s + 1)) as u64 + 1) };
        let last = i128::from(i) + i128::from(count) * i128::from(s);
        let unboxed = Value::int_fits(i) && Value::int_fits(s) && i64::try_from(last).is_ok_and(Value::int_fits);
        let (c, st) = if unboxed { (Value(count), Value::int(s)) } else { (self.heap.bigint(count as i64), self.heap.bigint(s)) };
        let iv = self.heap.int(i);
        for (r, v) in [(a, iv), (a + 1, c), (a + 2, st), (a + 3, iv)] {
            set(base, r, v);
        }
        Ok(true)
    }

    /// A step of a loop off the fast path (float or boxed integer); whether it continues.
    #[cold]
    pub(crate) fn for_step(&mut self, base: *mut Value, a: usize) -> bool {
        let step = reg(base, a + 2);
        if step.is_float() {
            let (i, l, s) = (reg(base, a).as_float() + step.as_float(), reg(base, a + 1).as_float(), step.as_float());
            if !(if s > 0.0 { i <= l } else { i >= l }) {
                return false;
            }
            set(base, a, Value::float(i));
            set(base, a + 3, Value::float(i));
            return true;
        }
        // SAFETY: a boxed loop's count and step are big integers (`int_prep`).
        let (count, s) = unsafe { ((*reg(base, a + 1).as_ptr::<BigInt>()).v as u64, (*step.as_ptr::<BigInt>()).v) };
        if count == 0 {
            return false;
        }
        let Some(N::I(i)) = number(reg(base, a)) else { unreachable!("an integer loop's index") };
        let c = self.heap.bigint((count - 1) as i64);
        let v = self.heap.int(i.wrapping_add(s));
        set(base, a + 1, c);
        set(base, a, v);
        set(base, a + 3, v);
        true
    }
}
